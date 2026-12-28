import type { Block } from './review';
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
/** Where the caret stands on screen, near enough to put a list beside it. */
export function caretBox(el: HTMLElement, at: number): { left: number; top: number; bottom: number } {
  const box = el.getBoundingClientRect();
  if (!(el instanceof HTMLTextAreaElement)) {
    const sel = el.ownerDocument.getSelection();
    const rect = sel?.rangeCount ? sel.getRangeAt(0).getBoundingClientRect?.() : undefined;
    return rect?.height ? rect : box;
  }
  // A text field does not tell, so its words are laid out a second time for one moment.
  const twin = el.ownerDocument.createElement('div'),
    mark = el.ownerDocument.createElement('span'),
    look = getComputedStyle(el);
  for (const key of ['font', 'letterSpacing', 'lineHeight', 'padding', 'border', 'boxSizing', 'textAlign', 'direction'] as const)
    twin.style[key] = look[key];
  Object.assign(twin.style, {
    position: 'fixed',
    visibility: 'hidden',
    whiteSpace: 'pre-wrap',
    overflowWrap: 'anywhere',
    left: box.left + 'px',
    top: box.top + 'px',
    width: el.offsetWidth + 'px',
  });
  twin.textContent = el.value.slice(0, at);
  // The rest of the word goes to the next line together with the caret before it.
  mark.textContent = /^\S+/.exec(el.value.slice(at))?.[0] ?? '\u200b';
  twin.append(mark);
  el.parentElement!.append(twin);
  const rect = mark.getClientRects()[0] ?? mark.getBoundingClientRect();
  twin.remove();
  return { left: rect.left, top: rect.top - el.scrollTop, bottom: rect.bottom - el.scrollTop };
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
