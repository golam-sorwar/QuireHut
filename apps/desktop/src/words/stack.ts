import {
  computed,
  onBeforeUnmount,
  onMounted,
  provide,
  reactive,
  ref,
  shallowReactive,
  shallowRef,
  watch,
  type CSSProperties,
  type Ref,
} from 'vue';
import type { WordEditor } from './editor';
import { blank, watermarkOf, type Part } from './edges';
import { spaces } from './layout';
import { forget } from './metrics';
import { edgeFor, flowsOf, GAP, pagesIn, px, roomOf, type Page } from './sheets';
import { pageKey, scaleKey } from './rooms';
import type { pagesOf } from './pagesOf';
import type { Item, Laid } from './paginate';
import type { Block, BlockLook, Edge, EdgeKind, Look } from './review';

interface Options {
  editor: WordEditor;
  sheets: ReturnType<typeof pagesOf>;
  /** Pages, or one long sheet. */
  on: Ref<boolean>;
  canvas: Ref<HTMLElement | undefined>;
  page: Ref<HTMLElement | undefined>;
  zoom: Ref<number>;
  normal: Ref<Look | undefined>;
  looks: { of: (b: Block) => BlockLook | undefined; para: (b: Block) => Look };
}
interface Weighed {
  key: string;
  part: Part;
  kind: EdgeKind;
  edge: Edge;
  style: CSSProperties;
}
/** All pages of a document on screen: what stands on each, which can be seen, and how to get to one. */
export function pageStack(o: Options) {
  const { blocks, index, loaded } = o.editor,
    { papers, book, setup } = o.sheets;
  const fresh = ref(0);
  // ---- the text ----
  const starts = shallowReactive<number[][]>([]),
    firstPages = shallowReactive<number[][]>([]);
  const parts = computed(() => flowsOf(blocks.value, setup.value));
  function laid(flow: number, layout: Laid) {
    const list = [0, ...layout.turns.map((t) => t.item)];
    if (starts[flow]?.join() !== list.join()) starts[flow] = list;
    firstPages[flow] = layout.on;
  }
  const all = computed(() => pagesIn(blocks.value, papers.value, book.value, parts.value, starts));
  const byFlow = computed(() => {
    const pages = parts.value.map((): Page[] => []);
    for (const p of all.value) pages[p.flow]!.push(p);
    return pages;
  });
  let slices: Block[][] = [];
  /** The same list for a part whose blocks did not change, so that only the pages someone writes on are drawn again. */
  const own = computed(() => {
    slices = parts.value.map((f, n) => {
      const next = blocks.value.slice(f.first, f.end),
        old = slices[n];
      return old?.length === next.length && next.every((b, i) => b === old[i]) ? old : next;
    });
    return slices;
  });
  const larger = computed(() => !loaded.value?.styles?.added);
  const gaps = computed(() => {
    const list = blocks.value.map((b): [Block, Look] => [b, o.looks.para(b)]);
    return list.map(([b, look], i) => (b.table ? { before: 0, after: 0 } : spaces(b, look, list[i - 1], list[i + 1])));
  });
  /** The room above a paragraph on screen. What the one before it already leaves free may count. */
  const above = (i: number) => {
    const { before } = gaps.value[i]!;
    return larger.value ? Math.max(0, before - (gaps.value[i - 1]?.after ?? 0)) : before;
  };
  function about(i: number): Omit<Item, 'lines'> {
    const b = blocks.value[i]!,
      look = o.looks.para(b),
      gap = gaps.value[i]!;
    const words = !b.table && !b.picture && !b.contents;
    return {
      before: (gap.before * 4) / 3,
      after: (gap.after * 4) / 3,
      tied: words && (look.keepNext ?? !!b.heading),
      breaks: b.format?.pageBreak === true,
      ends: !!o.looks.of(b)?.turns,
      text: words && look.widow !== false,
      whole: words && look.keepLines === true,
    };
  }

  // ---- header and footer ----
  const kinds = ['usual', 'first', 'even'] as const;
  const nameOf = (part: Part, kind: EdgeKind, section: number) => [section, part, kind].join('-');
  const edges = computed(() => {
    if (!o.on.value || !loaded.value) return [];
    const found: Weighed[] = [];
    papers.value.forEach((p, section) => {
      const width = px(p.width - p.left - p.binding - p.right) + 'px';
      for (const part of ['headers', 'footers'] as const)
        for (const kind of kinds) {
          const edge = edgeFor(papers.value, { section, kind }, part);
          if (edge && !blank(edge)) found.push({ key: nameOf(part, kind, section), part, kind, edge, style: { width } });
        }
    });
    return found;
  });
  const heights = reactive(new Map<string, number>()),
    names = new WeakMap<Element, string>();
  const scales =
    typeof ResizeObserver === 'undefined'
      ? undefined
      : new ResizeObserver((list) => {
          for (const { target, contentRect } of list) {
            const key = names.get(target);
            if (!key) continue;
            if (!target.isConnected) {
              scales?.unobserve(target);
              names.delete(target);
            } else if (heights.get(key) !== contentRect.height) heights.set(key, contentRect.height);
          }
        });
  function weigh(key: string, el: unknown) {
    if (el === null) heights.delete(key);
    if (!(el instanceof HTMLElement) || names.get(el) === key) return;
    names.set(el, key);
    scales?.observe(el);
  }
  const room = computed(() => {
    // Read each height here so a late image load also invalidates the page layout.
    const known = new Map(edges.value.map(({ key }) => [key, heights.get(key) ?? 0]));
    const height = (part: Part, p: Page) => known.get(nameOf(part, p.kind, p.section)) ?? 0;
    return (p: Page) => roomOf(papers.value[p.section] ?? papers.value.at(-1)!, height('headers', p), height('footers', p));
  });

  // ---- what can be seen ----
  const seen = shallowRef({ top: 0, bottom: 0 });
  const tall = (flow: number) => px(papers.value[parts.value[flow]!.section]!.height) + GAP;
  const tops = computed(() => {
    let y = 0;
    return parts.value.map((_, n) => {
      const top = y;
      y += tall(n) * (byFlow.value[n]!.length || 1);
      return top;
    });
  });
  function look() {
    const room = o.canvas.value?.getBoundingClientRect(),
      own = o.page.value?.getBoundingClientRect();
    if (!room || !own) return;
    const scale = o.zoom.value / 100,
      next = { top: (room.top - own.top) / scale, bottom: (room.bottom - own.top) / scale };
    if (Math.abs(next.top - seen.value.top) > 40 || Math.abs(next.bottom - seen.value.bottom) > 40) seen.value = next;
  }
  let resized: ResizeObserver | undefined;
  onMounted(() => {
    o.canvas.value?.addEventListener('scroll', look, { passive: true });
    if (typeof ResizeObserver !== 'undefined') {
      resized = new ResizeObserver(look);
      if (o.canvas.value) resized.observe(o.canvas.value);
      if (o.page.value) resized.observe(o.page.value);
    }
    // A font that arrives later has other letters.
    document.fonts?.addEventListener?.('loadingdone', refresh);
  });
  onBeforeUnmount(() => {
    o.canvas.value?.removeEventListener('scroll', look);
    resized?.disconnect();
    scales?.disconnect();
    document.fonts?.removeEventListener?.('loadingdone', refresh);
  });
  function refresh() {
    forget();
    fresh.value++;
  }
  watch([o.zoom, loaded, o.normal], () => fresh.value++, { flush: 'post' });
  const flows = computed(() =>
    parts.value.map((f, n) => {
      const pages = byFlow.value[n]!,
        top = tops.value[n]!,
        high = tall(n);
      const open = pages.find((p) => p.at === o.sheets.place.value && o.sheets.open.value);
      // One more page on both sides, so that a quick turn of the wheel does not show an empty place.
      const from = Math.floor((seen.value.top - top) / high) - 1,
        to = Math.floor((seen.value.bottom - top) / high) + 1;
      return {
        ...f,
        blocks: own.value[n]!,
        about: (i: number) => about(f.first + i),
        pages,
        from,
        to,
        editing: open?.n,
      };
    }),
  );
  const width = computed(() => Math.max(...parts.value.map((f) => px(papers.value[f.section]!.width))));
  const placeOf = (p: Page) => tops.value[p.flow]! + p.n * tall(p.flow);
  /** The page in the middle of the window. */
  const now = computed(() => {
    const middle = (seen.value.top + seen.value.bottom) / 2;
    let found = 0;
    for (const p of all.value) if (placeOf(p) <= middle) found = p.at;
    return found;
  });
  function show(p: Page, always = false) {
    const room = o.canvas.value;
    if (!room) return;
    const from = placeOf(p) * (o.zoom.value / 100);
    if (always || seen.value.top > placeOf(p) || seen.value.bottom < placeOf(p) + 200) room.scrollTo?.({ top: from });
  }
  // A heading that spans several pages belongs to the first one in the contents list.
  const pageOf = computed(() =>
    parts.value.flatMap((_, n) => {
      const pages = byFlow.value[n]!;
      return own.value[n]!.map((_, i) => pages[firstPages[n]?.[i] ?? 0]);
    }),
  );
  const scale = computed(() => (o.zoom.value / 100) * (globalThis.devicePixelRatio || 1));
  provide(scaleKey, scale);
  provide(pageKey, (i) => {
    const p = o.on.value ? pageOf.value[i] : undefined;
    return p && o.sheets.sample('page', { ...p, count: all.value.length });
  });
  /** The page closest to the window that belongs to this section and has this kind of header. */
  function nearest(section: number, kind?: EdgeKind) {
    const fit = all.value.filter((p) => p.section === section && (!kind || p.kind === kind));
    return fit.sort((a, b) => Math.abs(a.at - now.value) - Math.abs(b.at - now.value))[0] ?? all.value[now.value];
  }
  /** Why a new page begins here, when someone asked for it. */
  function cause(p: Page): { at: number; section: boolean; kept?: boolean } | undefined {
    if (!p.at) return;
    const flow = parts.value[p.flow]!,
      at = flow.first + (starts[p.flow]?.[p.n] ?? 0);
    if (!p.n) return { at: flow.first, section: true };
    // A paragraph can also begin here because the page before was full, and go on over several pages.
    const first = starts[p.flow]!.indexOf(at - flow.first) === p.n;
    if (!first) return;
    if (blocks.value[at]?.format?.pageBreak) return { at, section: false };
    const before = blocks.value[at - 1],
      look = before && o.looks.of(before);
    return look?.turns ? { at: at - 1, section: false, kept: !look.alone } : undefined;
  }
  return {
    flows,
    all,
    now,
    width,
    fresh,
    gaps,
    above,
    larger,
    edges,
    weigh,
    room,
    laid,
    show,
    nearest,
    cause,
    mark: (p: Page) => watermarkOf(papers.value, p.section),
    sample: (p: Page) => (field: string) => o.sheets.sample(field, { ...p, count: all.value.length }),
    toCaret: () => o.editor.settle(),
    index,
  };
}
