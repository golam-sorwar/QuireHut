import type { WordEditor } from './editor';
import { paragraph } from './layout';
import { valid, type Span } from './runs';

/** The letter under the pointer, counted from the start of its paragraph. */
export function letterAt(el: HTMLElement, x: number, y: number): number {
  const length = el instanceof HTMLTextAreaElement ? el.value.length : (el.textContent?.length ?? 0);
  const doc = el.ownerDocument as Document & { caretRangeFromPoint?: (x: number, y: number) => Range | null };
  const position = doc.caretPositionFromPoint?.(x, y);
  const old = position ? undefined : doc.caretRangeFromPoint?.(x, y);
  const node = position?.offsetNode ?? old?.startContainer,
    offset = position?.offset ?? old?.startOffset ?? 0;
  if (node === el) return el instanceof HTMLTextAreaElement ? Math.min(offset, length) : offset ? length : 0;
  if (!node || !el.contains(node)) {
    const box = el.getBoundingClientRect();
    return y < box.top || (y < box.bottom && x < box.left + box.width / 2) ? 0 : length;
  }
  const before = doc.createRange();
  before.selectNodeContents(el);
  before.setEnd(node, offset);
  return Math.min(before.toString().length, length);
}

/** Selecting with the mouse from one paragraph into another. Inside one paragraph the browser does it. */
export function dragSelection(editor: WordEditor) {
  const { blocks, index, span, draft, busy } = editor;
  let from: { i: number; at: number } | undefined;
  const line = (e: MouseEvent) => {
    const el = (e.target as HTMLElement).closest?.<HTMLElement>('[data-at]');
    const i = Number(el?.dataset.at);
    return el && paragraph(blocks.value[i]) ? { el, i, at: letterAt(el, e.clientX, e.clientY) } : undefined;
  };
  function down(e: MouseEvent) {
    // Pressing somewhere else ends a selection of several paragraphs, as the next key would replace all of them.
    if (!e.button && !e.shiftKey && span.value && span.value.start !== span.value.end) span.value = undefined;
    from = e.button || e.shiftKey || busy.value || draft.value.trim() ? undefined : line(e);
  }
  function move(e: MouseEvent) {
    if (!from) return;
    if (!(e.buttons & 1)) return up();
    const to = line(e);
    if (!to) return;
    const several = span.value && span.value.start !== span.value.end;
    if (to.i === from.i && !several) return;
    e.preventDefault();
    const [a, b] = to.i < from.i || (to.i === from.i && to.at < from.at) ? [to, from] : [from, to];
    const next: Span = { start: a.i, end: b.i, from: a.at, to: b.at };
    if (!valid(blocks.value, next)) return;
    index.value = from.i;
    span.value = next;
  }
  function up() {
    from = undefined;
  }
  return { down, move, up };
}
