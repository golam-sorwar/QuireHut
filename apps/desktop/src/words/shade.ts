import type { Span } from './runs';

const NAME = 'word-selection';
interface Registry {
  set: (name: string, value: unknown) => void;
  delete: (name: string) => void;
}
const registry = () => (globalThis.CSS as unknown as { highlights?: Registry } | undefined)?.highlights;
const Shade = () => (globalThis as { Highlight?: new (...ranges: Range[]) => unknown }).Highlight;

function part(el: HTMLElement, from: number, to: number): Range | undefined {
  const range = el.ownerDocument.createRange();
  const nodes = el.ownerDocument.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  let at = 0,
    open = false;
  while (nodes.nextNode()) {
    const node = nodes.currentNode,
      end = at + (node.textContent?.length ?? 0);
    if (!open && from <= end) {
      range.setStart(node, from - at);
      open = true;
    }
    if (open && to <= end) {
      range.setEnd(node, to - at);
      return range;
    }
    at = end;
  }
  return;
}
/** Paint a selection over several paragraphs letter for letter. False when this window cannot: then whole paragraphs are
 * shaded instead. */
export function shade(page: HTMLElement | undefined, span?: Span): boolean {
  const marks = registry(),
    Mark = Shade();
  if (!marks || !Mark) return false;
  marks.delete(NAME);
  if (!page || !span || span.start === span.end) return true;
  const ranges: Range[] = [];
  for (let i = span.start; i <= span.end; i++) {
    const el = page.querySelector<HTMLElement>('[data-at="' + i + '"]');
    const range = el && part(el, i === span.start ? span.from : 0, i === span.end ? span.to : (el.textContent?.length ?? 0));
    if (range) ranges.push(range);
  }
  marks.set(NAME, new Mark(...ranges));
  return true;
}
