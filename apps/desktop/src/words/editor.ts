import { computed, nextTick, ref, shallowRef } from 'vue';
import { settings } from '@/lib/store';
import { STEP } from './formatting';
import { heading, paragraph } from './layout';
import { cut, merge, pasteAt, pasteBlocks, pieceAt, rangeStyle, split, valid, type Mark, type Span } from './runs';
import { place, selection } from './selection';
import { edit, track, type Block, type Review } from './review';

interface HistoryEntry {
  blocks: Block[];
  index: number;
  selection?: Span;
}
interface Options {
  /** The sheet on screen, where the caret is placed. */
  page: () => HTMLElement | undefined;
  /** Something in the review margin needs an answer first. */
  review: () => void;
  /** A new suggestion was written. */
  suggested: () => void;
}
function typedPart(before: string, after: string) {
  let from = 0;
  while (from < before.length && before[from] === after[from]) from++;
  return after.slice(from, from + after.length - before.length);
}
/** The words of one document: its paragraphs, the selection, undo and every change to them. It knows nothing of files. */
export function wordEditor(o: Options) {
  const blocks = shallowRef<Block[]>([]),
    saved = shallowRef<Block[]>([]),
    loaded = shallowRef<Review>();
  const index = ref(0),
    message = ref(''),
    busy = ref(false),
    draft = ref(''),
    mode = ref('edit');
  const span = shallowRef<Span>();
  const historyEntry = (): HistoryEntry => ({ blocks: blocks.value, index: index.value, selection: span.value });
  const back = shallowRef<HistoryEntry[]>([]),
    forward = shallowRef<HistoryEntry[]>([]);
  const selected = computed(() => blocks.value[index.value]);
  const ready = computed(() => !!loaded.value && !busy.value);
  const canFormat = computed(() => ready.value && paragraph(selected.value));
  const activeFormat = computed(() => {
    const b = selected.value;
    if (!b?.runs?.length) return b;
    const at = span.value?.from ?? 0;
    return { ...b, format: { ...b.format, ...pieceAt(b, at).format } };
  });
  /** Letters typed in one go are taken back in one go. A new word or a pause starts a new step. */
  let typing: { blocks: Block[]; index: number; at: number; space: boolean } | undefined;
  function change(next: Block[], join = false) {
    if (busy.value) return;
    if (next.length > 10000) {
      message.value = 'Keep this document under 10,000 paragraphs and objects.';
      return;
    }
    if (next[0] !== blocks.value[0] && next[0]) {
      const first = blocks.value[0];
      if (first?.paper && !next[0].paper) next[0] = { ...next[0], paper: first.paper };
      if (first?.section && !next[0].section) next[0] = { ...next[0], section: first.section };
    }
    if (!join) back.value = [...back.value.slice(-199), historyEntry()];
    typing = undefined;
    forward.value = [];
    blocks.value = next;
    message.value = '';
  }
  function replace(i: number, b: Block, join = false) {
    const next = blocks.value.slice();
    next[i] = { ...b, source: blocks.value[i]?.source };
    change(next, join);
  }
  function input(text: string) {
    const block = selected.value;
    if (!block || busy.value) return;
    const next = edit(block, text, mode.value === 'suggest', settings.author);
    if (next !== block) {
      const one = Math.abs(text.length - block.text.length) === 1,
        added = text.length > block.text.length;
      const space = added && /\s$/.test(typedPart(block.text, text)),
        now = Date.now();
      const join =
        one &&
        !!typing &&
        typing.blocks === blocks.value &&
        typing.index === index.value &&
        now - typing.at < 1200 &&
        !(typing.space && !space);
      replace(index.value, next, join);
      typing = one ? { blocks: blocks.value, index: index.value, at: now, space } : undefined;
    }
    if (next.before !== undefined) o.suggested();
  }
  function undo(redo = false) {
    const from = redo ? forward : back,
      to = redo ? back : forward;
    if (busy.value || !from.value.length) return;
    const entry = from.value.at(-1)!;
    if (draft.value.trim() && (entry.blocks.length <= index.value || entry.index !== index.value)) {
      message.value = 'Add or clear the comment before removing its paragraph.';
      o.review();
      return;
    }
    to.value = [...to.value, historyEntry()];
    blocks.value = entry.blocks;
    from.value = from.value.slice(0, -1);
    index.value = Math.min(entry.index, blocks.value.length - 1);
    span.value = entry.selection;
    const sel = entry.selection;
    if (sel && sel.start === index.value && sel.end === index.value && paragraph(selected.value)) {
      const indexBefore = index.value;
      void nextTick(() => {
        if (index.value !== indexBefore) return;
        const target = o.page()?.querySelector<HTMLElement>('[data-at="' + indexBefore + '"]');
        if (!target) return;
        if (document.activeElement?.closest('[data-at]')) target.focus();
        place(target, sel.from, sel.to);
      });
    }
  }
  function focus(i: number, offset?: number, end = offset) {
    if (i !== index.value && draft.value.trim()) {
      message.value = 'Add or clear the comment before switching paragraphs.';
      return;
    }
    index.value = i;
    const at = offset ?? blocks.value[i]?.text.length ?? 0;
    span.value = { start: i, end: i, from: at, to: end ?? at };
    void nextTick(() => {
      const target = o.page()?.querySelector<HTMLElement>('[data-at="' + i + '"]');
      target?.focus();
      if (target) place(target, at, end ?? at);
      target?.scrollIntoView?.({ block: 'nearest' });
    });
  }
  function append() {
    if (draft.value.trim()) {
      message.value = 'Finish your comment first.';
      return;
    }
    change([...blocks.value, { text: '', locked: false }]);
    focus(blocks.value.length - 1);
  }
  function capture(event: Event) {
    const el = event.target as HTMLElement;
    const range = selection(el, index.value);
    if (range) span.value = range;
  }
  function current(): Span {
    const i = index.value;
    const fallback = selected.value?.text.length ?? 0;
    return span.value && span.value.start <= i && span.value.end >= i
      ? span.value
      : { start: i, end: i, from: fallback, to: fallback };
  }
  function activeRange() {
    const s = current();
    if (s.start === s.end && s.from === s.to) return { ...s, from: 0, to: selected.value?.text.length ?? 0 };
    return s;
  }
  function blocked() {
    message.value = 'Choose editable paragraphs without comments or pending suggestions.';
  }
  function mark(style: Mark) {
    const range = activeRange();
    const next = rangeStyle(blocks.value, range, style);
    if (!next) return blocked();
    change(next);
    const s = current();
    if (s.start === s.end && document.activeElement?.closest('.writer [data-at]')) focus(s.start, s.from, s.to);
  }
  function format(b: Block) {
    const s = activeRange();
    if (!valid(blocks.value, s)) return blocked();
    const next = blocks.value.slice();
    for (let i = s.start; i <= s.end; i++) {
      const block = next[i]!;
      if (!b.format) {
        next[i] = { ...block, format: undefined, runs: block.runs?.map((p) => ({ ...p, format: undefined })) };
      } else {
        const { size, bold } = b.format;
        next[i] = {
          ...block,
          heading: b.heading,
          format: { ...block.format, size, bold },
          runs: block.runs?.map((p) => ({ ...p, format: { ...p.format, size, bold } })),
        };
      }
    }
    change(next);
  }
  function listStyle(kind: 'bullet' | 'number' | 'deeper' | 'less') {
    const s = activeRange();
    if (!valid(blocks.value, s)) return blocked();
    change(
      blocks.value.map((b, i) => {
        if (i < s.start || i > s.end) return b;
        const level = b.list?.level ?? 0;
        if (kind === 'deeper' || kind === 'less')
          return {
            ...b,
            list:
              kind === 'less' && !level
                ? undefined
                : { kind: b.list?.kind ?? 'bullet', level: Math.min(8, level + (kind === 'deeper' ? 1 : -1)) },
          };
        return { ...b, list: b.list?.kind === kind ? undefined : { kind, level } };
      }),
    );
  }
  /** One step in or out. A list item goes a level deeper instead. */
  function indent(by: 1 | -1) {
    if (selected.value?.list) return listStyle(by > 0 ? 'deeper' : 'less');
    const at = Math.round((selected.value?.format?.indent ?? 0) / STEP) + by;
    if (at <= 8) mark({ indent: at > 0 ? at * STEP : undefined });
  }
  /** Back to the look of the paragraph style. Links, footnotes, lists and page breaks are not a look. */
  function clear() {
    const s = activeRange();
    const plain: Mark = {};
    for (const key of ['bold', 'italic', 'underline', 'strike', 'position', 'font', 'size', 'color', 'highlight'] as const)
      plain[key] = undefined;
    const all = s.start !== s.end || (!s.from && s.to === selected.value?.text.length);
    if (all) for (const key of ['align', 'spacing', 'indent', 'before', 'after'] as const) plain[key] = undefined;
    const next = rangeStyle(blocks.value, s, plain);
    if (!next) return blocked();
    // The look of a heading is written beside its style, so it has to be put back.
    for (let i = s.start; i <= s.end; i++) if (next[i]!.heading && all) next[i] = heading(next[i]!, next[i]!.heading!);
    change(next);
  }
  function choose(i: number, event: MouseEvent) {
    if (event.shiftKey && paragraph(selected.value)) {
      extend(i);
      return;
    }
    const el = event.currentTarget as HTMLElement;
    const range = selection(el, i);
    focus(i, range?.from, range?.to);
  }
  function extend(i: number) {
    const s = current(),
      anchor = index.value;
    const range: Span =
      i < anchor
        ? { start: i, end: anchor, from: 0, to: s.end === anchor ? s.to : s.from }
        : { start: anchor, end: i, from: s.start === anchor ? s.from : s.to, to: blocks.value[i]?.text.length ?? 0 };
    if (!valid(blocks.value, range)) return blocked();
    span.value = range;
    o.page()
      ?.querySelector('[data-at="' + i + '"]')
      ?.scrollIntoView?.({ block: 'nearest' });
  }
  function insertItems(items: Block[]) {
    if (!ready.value || !items.length || draft.value.trim()) return;
    const s = current(),
      next = blocks.value.slice();
    let i = s.start;
    if (!paragraph(selected.value)) {
      next.splice(++i, 0, ...items);
    } else {
      if (!valid(next, s, true)) return blocked();
      const [left] = split(next[s.start]!, s.from),
        [, right] = split(next[s.end]!, s.to);
      const before = !!left.text || !right.text;
      const sequence = [
        ...(before ? [left] : []),
        ...items,
        ...(right.text
          ? [before ? right : { ...right, source: next[s.start]!.source, paper: left.paper, section: left.section }]
          : []),
      ];
      if (!before) {
        delete sequence.at(-1)!.paper;
        delete sequence.at(-1)!.section;
      }
      next.splice(i, s.end - i + 1, ...sequence);
      if (before) i++;
    }
    change(next);
    focus(i);
  }
  function clipboard(e: ClipboardEvent) {
    const s = current();
    if (s.start === s.end || !e.clipboardData || !valid(blocks.value, s)) return;
    e.preventDefault();
    const data = blocks.value
      .slice(s.start, s.end + 1)
      .map((b, j) => b.text.slice(j === 0 ? s.from : 0, s.start + j === s.end ? s.to : undefined))
      .join('\n');
    e.clipboardData.setData('text/plain', data);
    if (e.type === 'cut') {
      const next = cut(blocks.value, s);
      if (!next || draft.value.trim()) return blocked();
      change(next);
      focus(s.start, s.from);
    }
  }
  function paste(e: ClipboardEvent) {
    e.preventDefault();
    const text = e.clipboardData?.getData('text/plain');
    if (!text || busy.value || !paragraph(selected.value)) return;
    if (current().start === current().end) capture(e);
    const s = current(),
      items = pasteBlocks(text, e.clipboardData?.getData('text/html'));
    if (!items.length) {
      message.value = 'Paste a smaller selection.';
      return;
    }
    if (items[0]!.table) {
      insertItems(items);
      return;
    }
    if (s.start === s.end && items.length === 1) {
      const b = selected.value!;
      const inserted = items[0]!.text;
      const next = pasteAt(b, s.from, s.to, items[0]!);
      replace(s.start, track(b, next, mode.value === 'suggest', settings.author));
      focus(s.start, s.from + inserted.length);
      return;
    }
    const next = cut(blocks.value, s);
    if (!next) return blocked();
    const [left, right] = split(next[s.start]!, s.from);
    items[0] = merge(left, items[0]!);
    const end = items.at(-1)!.text.length;
    items[items.length - 1] = merge(items.at(-1)!, right);
    next.splice(s.start, 1, ...items);
    change(next);
    focus(s.start + items.length - 1, end);
  }
  function toggle(key: 'bold' | 'italic' | 'underline') {
    const b = selected.value;
    if (!paragraph(b)) return;
    mark({ [key]: !activeFormat.value?.format?.[key] });
  }
  return {
    blocks,
    saved,
    loaded,
    index,
    span,
    message,
    busy,
    draft,
    mode,
    back,
    forward,
    selected,
    ready,
    canFormat,
    activeFormat,
    change,
    replace,
    input,
    undo,
    focus,
    append,
    capture,
    current,
    activeRange,
    blocked,
    mark,
    format,
    listStyle,
    indent,
    clear,
    choose,
    extend,
    insertItems,
    clipboard,
    paste,
    toggle,
  };
}
export type WordEditor = ReturnType<typeof wordEditor>;
