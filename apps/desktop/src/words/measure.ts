/** A part of the screen that no line may stand in, between the text of two pages. */
export type Bar = readonly [top: number, bottom: number];

interface Line {
  top: number;
  bottom: number;
}
/** The letters of an element, joined to lines. */
function rows(rects: Iterable<DOMRect>): Line[] {
  const all = [...rects].filter((r) => r.height > 0).sort((a, b) => a.top - b.top || a.bottom - b.bottom);
  const lines: Line[] = [];
  for (const r of all) {
    const last = lines.at(-1);
    // A raised letter still belongs to its line.
    if (last && r.top < (last.top + last.bottom) / 2) last.bottom = Math.max(last.bottom, r.bottom);
    else lines.push({ top: r.top, bottom: r.bottom });
  }
  return lines;
}
/** The height of every line in this box, without what stands between two pages. The boxes of the letters are smaller than
 * their lines, so the room between two lines is shared out to both. */
export function lineHeights(box: Line, letters: Iterable<DOMRect>, bars: readonly Bar[], usual: number): number[] {
  const lines = rows(letters);
  if (!lines.length) return [box.bottom - box.top || usual];
  const free = (from: number, to: number) => (bars.some(([a, b]) => a < to && b > from) ? undefined : Math.max(0, to - from));
  return lines.map((line, i) => {
    const before = lines[i - 1],
      next = lines[i + 1];
    const share = (n: number | undefined, half: boolean) => (n === undefined ? undefined : half ? n / 2 : n);
    const up = share(free(before?.bottom ?? box.top, line.top), !!before),
      down = share(free(line.bottom, next?.top ?? box.bottom), !!next),
      own = line.bottom - line.top;
    if (up === undefined && down === undefined) return Math.max(own, usual);
    return own + (up ?? down!) + (down ?? up!);
  });
}
/** A screen rounds the height of every line, at each zoom to another one. On a page that adds up, and can
 * move a line to another one. When all lines are as high as their style says, that is their height. */
export function exact(lines: number[], styled: readonly number[]): number[] {
  const height = styled[0];
  if (!height || styled.some((h) => Math.abs(h - height) > 0.001)) return lines;
  const off = lines.reduce((sum, h) => sum + h, 0) - lines.length * height;
  return Math.abs(off) < 0.6 + lines.length / 32 ? lines.map(() => height) : lines;
}
/** The heights of the lines of text in an element, in pixels of the page at 100 percent. */
export function linesOf(el: HTMLElement, scale: number, bars: readonly Bar[]): number[] {
  const high = (e: Element) => parseFloat(getComputedStyle(e).lineHeight) || 0;
  const usual = high(el) * scale;
  // Every paragraph for itself, as the box of a whole paragraph is no line.
  const rects = [...el.children].flatMap((child) => {
    const range = el.ownerDocument.createRange();
    range.selectNodeContents(child);
    return [...(range.getClientRects?.() ?? [])];
  });
  const lines = lineHeights(el.getBoundingClientRect(), rects, bars, usual).map((h) => h / scale);
  const words = [...el.querySelectorAll('.para > span')];
  return words.length && words.length === el.querySelectorAll('.para > *').length ? exact(lines, words.map(high)) : lines;
}
