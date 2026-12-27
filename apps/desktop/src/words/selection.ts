import type { Span } from './runs';

export function selection(el: HTMLElement, index: number): Span | undefined {
  if (el instanceof HTMLTextAreaElement) return { start: index, end: index, from: el.selectionStart, to: el.selectionEnd };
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
  if (el instanceof HTMLTextAreaElement) {
    if (el.selectionStart !== from || el.selectionEnd !== to) el.setSelectionRange(from, to);
    return;
  }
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
