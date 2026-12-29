import type { Block } from './review';
import type { Span } from './runs';

export function selection(el: HTMLElement, index: number): Span | undefined {
  const sel = el.ownerDocument.getSelection();
  if (!sel?.rangeCount) return;
  const r = sel.getRangeAt(0);
  if (!el.contains(r.commonAncestorContainer)) return;
  const before = r.cloneRange();
  before.selectNodeContents(el);
  before.setEnd(r.startContainer, r.startOffset);
  const from = before.toString().length;
  return { start: index, end: index, from, to: from + r.toString().length };
}
export function place(el: HTMLElement, from: number, to: number) {
  if (!el.hasAttribute('contenteditable')) return;
  const doc = el.ownerDocument,
    sel = doc.getSelection();
  if (!sel) return;
  const offset = (at: number): [Node, number] => {
    const nodes = doc.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    while (nodes.nextNode()) {
      const n = nodes.currentNode,
        len = n.textContent?.length ?? 0;
      if (at <= len) return [n, at];
      at -= len;
    }
    return [el, el.childNodes.length];
  };
  const range = doc.createRange();
  range.setStart(...offset(from));
  range.setEnd(...offset(to));
  sel.removeAllRanges();
  sel.addRange(range);
}
/** Where the letters of an element begin and end on screen. Its box can reach over the gap between two pages. */
export function lettersBox(el: HTMLElement): { top: number; bottom: number } {
  const range = el.ownerDocument.createRange();
  range.selectNodeContents(el);
  const rects = [...(range.getClientRects?.() ?? [])].filter((r) => r.height);
  if (!rects.length) return el.getBoundingClientRect();
  return { top: Math.min(...rects.map((r) => r.top)), bottom: Math.max(...rects.map((r) => r.bottom)) };
}
/** Where the caret stands on screen, near enough to put a list beside it. */
export function caretBox(el: HTMLElement): { left: number; top: number; bottom: number } {
  const box = el.getBoundingClientRect();
  const sel = el.ownerDocument.getSelection();
  const rect = sel?.rangeCount ? sel.getRangeAt(0).getBoundingClientRect?.() : undefined;
  return rect?.height ? rect : box;
}

/** The chosen words, or the paragraph at the cursor, as plain text. */
export function chosenWords(blocks: readonly Block[], s: Span) {
  const own = blocks.slice(s.start, s.end + 1).map((b) => b.text);
  if (s.start !== s.end || s.from !== s.to) {
    own[own.length - 1] = own.at(-1)?.slice(0, s.to) ?? '';
    own[0] = own[0]?.slice(s.from) ?? '';
  }
  return own.join('\n').trim();
}
