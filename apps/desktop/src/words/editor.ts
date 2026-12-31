import { computed, nextTick, ref, shallowRef } from 'vue';
import { settings } from '@/lib/store';
import { STEP } from './formatting';
import { fromRight, heading, headingSize, paragraph, turned } from './layout';
import { clean } from './clean';
import { joined } from './paper';
import { styleLooks } from './looks';
import { cut, pasteAt, pasteBlocks, pasteLines, pieceAt, rangeStyle, split, valid, type Mark, type Span } from './runs';
import { place, selection } from './selection';
import { edit, track, wholeDocument, type Block, type Review } from './review';
import { recount, recounted } from './numbering';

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
  const looks = styleLooks(loaded, blocks);
  const rtl = (b: Block) => fromRight(b, looks.of(b)?.para);
  /** What the tools show. "Left" is the left side of the paper here, whichever way the paragraph runs. */
  const activeFormat = computed(() => {
    const b = selected.value;
    if (!b) return b;
    const words = b.runs?.length ? pieceAt(b, span.value?.from ?? 0).format : undefined;
    return { ...b, format: turned({ ...b.format, ...words }, rtl(b)) };
  });
  /** Letters typed in one go are taken back in one go. A new word or a pause starts a new step. */
  let typing: { blocks: Block[]; index: number; at: number; space: boolean; place?: string } | undefined;
  /** Where a selection of several paragraphs began, and the paragraph its other end is in. */
  let ends: { span: Span; pivot: { i: number; at: number }; moving: number } | undefined;
  function change(list: Block[], join = false) {
    if (busy.value) return;
    const next = list.map(clean);
    if (next.length > 10000) {
      message.value = 'Keep this document under 10,000 paragraphs and objects.';
      return;
    }
    if (next[0] !== blocks.value[0] && next[0]) {
      const first = blocks.value[0];
      for (const key of wholeDocument)
        if (first?.[key] !== undefined && next[0][key] === undefined) next[0] = { ...next[0], [key]: first[key] };
    }
    if (!join) back.value = [...back.value.slice(-199), historyEntry()];
    typing = undefined;
    forward.value = [];
    blocks.value = loaded.value?.setup ? joined(blocks.value, next, loaded.value.setup) : next;
    message.value = '';
  }
  function replace(i: number, b: Block, join = false) {
    const next = blocks.value.slice();
    next[i] = { ...b, source: blocks.value[i]?.source };
    change(next, join);
  }
  /** `place` names a field inside an object, such as one cell of a table. */
  function typeInto(i: number, next: Block, before: string, after: string, place?: string) {
    const one = Math.abs(after.length - before.length) === 1,
      added = after.length > before.length;
    const space = added && /\s$/.test(typedPart(before, after)),
      now = Date.now();
    const join =
      one &&
      !!typing &&
      typing.blocks === blocks.value &&
      typing.index === i &&
      typing.place === place &&
      now - typing.at < 1200 &&
      !(typing.space && !space);
    replace(i, next, join);
    typing = one ? { blocks: blocks.value, index: i, at: now, space, place } : undefined;
  }
  function input(text: string) {
    const block = selected.value;
    if (!block || busy.value) return;
    const next = edit(block, text, mode.value === 'suggest', settings.author);
    if (next !== block) typeInto(index.value, next, block.text, text);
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
    // The line with the keyboard may be one that goes away now.
    const writing = !!document.activeElement?.closest('[data-at]');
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
        if (writing) target.focus();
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
    const wanted = { start: i, end: i, from: at, to: end ?? at },
      shown = blocks.value;
    span.value = wanted;
    void nextTick(() => {
      const target = o.page()?.querySelector<HTMLElement>('[data-at="' + i + '"]');
      target?.focus();
      if (target) place(target, at, end ?? at);
      // Taking the keyboard reports the caret the browser put there first.
      if (index.value === i && blocks.value === shown) span.value = wanted;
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
  /** A suggestion belongs to the words of one paragraph. Anything larger would change the text without a trace. */
  function untracked() {
    if (mode.value !== 'suggest') return false;
    message.value = 'Suggestions stay inside one paragraph. Switch to Editing to split, join or remove paragraphs.';
    return true;
  }
  /** After a tool was used, writing goes on where it was. A field of the toolbar keeps the keyboard. */
  function settle() {
    const active = document.activeElement;
    if (active?.matches('input,select,[role=slider]') && !active.closest('[data-at]')) return;
    const s = current();
    if (s.start === s.end) return focus(s.start, s.from, s.to);
    void nextTick(() =>
      o
        .page()
        ?.querySelector<HTMLElement>('[data-at="' + index.value + '"]')
        ?.focus({ preventScroll: true }),
    );
  }
  function mark(style: Mark) {
    const range = activeRange();
    const next = rangeStyle(blocks.value, range, style);
    if (!next) return blocked();
    if (style.align) for (let i = range.start; i <= range.end; i++) next[i] = turnedBlock(next[i]!);
    change(next);
    settle();
  }
  const turnedBlock = (b: Block): Block => (rtl(b) ? { ...b, format: turned({ ...b.format }, true) } : b);
  /** Gives the paragraphs the style of a heading. 0 is normal text. */
  function format(level: number) {
    const s = activeRange();
    if (!valid(blocks.value, s)) return blocked();
    change(blocks.value.map((b, i) => (i < s.start || i > s.end ? b : heading(b, level, looks.styled(level)))));
    settle();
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
                : { kind: 'bullet' as const, ...b.list, level: Math.min(8, level + (kind === 'deeper' ? 1 : -1)) },
          };
        return { ...b, list: b.list?.kind === kind ? undefined : { kind, level } };
      }),
    );
    settle();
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
    if (all)
      for (const key of ['align', 'spacing', 'indent', 'right', 'first', 'before', 'after'] as const) plain[key] = undefined;
    let next: Block[] | undefined = rangeStyle(blocks.value, s, plain);
    if (!next) return blocked();
    // A document without a style for this heading has its look beside the words, so it has to be put back.
    for (let i = s.start; i <= s.end; i++) {
      const b: Block = next[i]!;
      if (!b.heading || looks.styled(b.heading) || !b.text) continue;
      const part: Span = { start: i, end: i, from: i === s.start ? s.from : 0, to: i === s.end ? s.to : b.text.length };
      next = rangeStyle(next, part, { bold: true, size: headingSize(b.heading) }) ?? next;
    }
    change(next);
    settle();
  }
  /** What follows the cursor begins on a new page. */
  function pageBreak() {
    const s = current(),
      b = selected.value;
    if (!paragraph(b) || s.start !== s.end) return blocked();
    if (!s.from) return mark({ pageBreak: true });
    if (s.from < b.text.length && (untracked() || !valid(blocks.value, s, true)))
      return mode.value === 'suggest' ? undefined : blocked();
    enter(s.start, s.from, true);
  }
  /** A new paragraph at the cursor. At the end it touches no words, so it may follow a suggestion or a comment too. */
  function enter(i: number, at: number, page = false) {
    const next = blocks.value.slice(),
      b = next[i]!;
    const [left, right] = split(b, at);
    if (!right.text && b.heading) {
      delete right.heading;
      delete right.format;
      delete right.like;
    }
    if (page) right.format = { ...right.format, pageBreak: true };
    next.splice(i, 1, at === b.text.length ? b : left, right);
    change(next);
    focus(i + 1, 0);
  }
  const element = (i: number) => o.page()?.querySelector<HTMLElement>('[data-at="' + i + '"]') ?? undefined;
  function choose(i: number, event: MouseEvent) {
    if (event.shiftKey && paragraph(selected.value)) {
      extend(i);
      return;
    }
    const el = event.currentTarget as HTMLElement;
    const range = selection(el, i);
    focus(i, range?.from, range?.to);
  }
  /** The paragraph the free end of the selection is in. */
  function moving() {
    const s = current();
    if (ends && ends.span === span.value) return ends.moving;
    return index.value === s.start ? s.end : s.start;
  }
  /** The end where the selection began stays. The other one goes to this paragraph, and also back again. */
  function extend(i: number) {
    const s = current(),
      from = index.value;
    const pivot =
      ends && ends.span === span.value
        ? ends.pivot
        : { i: from, at: s.start === s.end ? (i < from ? s.to : s.from) : from === s.start ? s.from : s.to };
    if (i === pivot.i) return focus(i, pivot.at);
    const range: Span =
      i < pivot.i
        ? { start: i, end: pivot.i, from: 0, to: pivot.at }
        : { start: pivot.i, end: i, from: pivot.at, to: blocks.value[i]?.text.length ?? 0 };
    if (!valid(blocks.value, range)) return blocked();
    span.value = range;
    ends = { span: range, pivot, moving: i };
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
      const divided = left.text && right.text,
        replaced = s.start !== s.end || s.from !== s.to;
      if ((divided || replaced) && untracked()) return;
      const sequence = [...(before ? [left] : []), ...items, ...(right.text ? [right] : [])];
      next.splice(i, s.end - i + 1, ...sequence);
      if (before) i++;
    }
    settleCounted(next);
    focus(i);
  }
  /** Paragraphs arrived, left or changed place: their plain numbers count from the front again. */
  function settleCounted(next: Block[]) {
    const counted = recount(next);
    change(counted.blocks);
    if (counted.captions || counted.sources) message.value = recounted;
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
      if (untracked()) return;
      const next = cut(blocks.value, s);
      if (!next || draft.value.trim()) return blocked();
      settleCounted(next);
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
    if (untracked()) return;
    const next = cut(blocks.value, s);
    if (!next) return blocked();
    const end = items.at(-1)!.text.length;
    next.splice(s.start, 1, ...pasteLines(next[s.start]!, s.from, items));
    settleCounted(next);
    focus(s.start + items.length - 1, items.length > 1 ? end : s.from + end);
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
    looks,
    change,
    replace,
    typeInto,
    input,
    undo,
    focus,
    append,
    capture,
    current,
    activeRange,
    blocked,
    untracked,
    enter,
    pageBreak,
    settle,
    moving,
    element,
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
