/** Puts the words of a scanned page into cells by the gaps between them, so a cell can hold several words. */
import type { Area } from '@/bindings/Area';
import type { OcrPage } from '@/bindings/OcrPage';
import type { OcrWord } from '@/bindings/OcrWord';
import { checkedTable } from './index';

interface Placed {
  word: OcrWord;
  area: Area;
}
export type ScanLine = Placed[];
/** An area as it stands once the page is turned upright. */
function upright(a: Area, p: OcrPage): Area {
  if (p.turn === 90) return { x: p.height - a.y - a.h, y: a.x, w: a.h, h: a.w };
  if (p.turn === 180) return { x: p.width - a.x - a.w, y: p.height - a.y - a.h, w: a.w, h: a.h };
  if (p.turn === 270) return { x: a.y, y: p.width - a.x - a.w, w: a.h, h: a.w };
  return a;
}
const right = (a: Area) => a.x + a.w;
const middle = (a: Area) => a.y + a.h / 2;
function median(numbers: number[]) {
  const sorted = numbers.toSorted((a, z) => a - z);
  return sorted[Math.floor(sorted.length / 2)] ?? 0;
}
/** Whether two parts stand beside each other on one line. A scan can lean, so their nearest words are compared. */
function beside(a: ScanLine, b: ScanLine) {
  const [left, other] = a[0]!.area.x <= b[0]!.area.x ? [a, b] : [b, a];
  const from = left.at(-1)!.area,
    to = other[0]!.area;
  if (right(from) > to.x + Math.min(from.h, to.h) / 2) return false;
  return Math.abs(middle(from) - middle(to)) < Math.max(from.h, to.h) / 2;
}
/** The lines of the page from the top. A wide gap often makes the reader see one line as several, which are joined here. */
export function scanLines(page: OcrPage): ScanLine[] | undefined {
  if (page.vertical || page.words.length > 5000) return;
  const parts = new Map<string, ScanLine>();
  for (const word of page.words) {
    if (/[\p{Cc}\p{Cs}\u2028\u2029\ufffe\uffff]/u.test(word.text)) return;
    const key = word.block + ':' + word.line;
    const part = parts.get(key);
    const placed = { word, area: upright(word.area, page) };
    if (part) part.push(placed);
    else parts.set(key, [placed]);
  }
  const lines: ScanLine[] = [];
  const sorted = [...parts.values()].map((part) => part.toSorted((a, z) => a.area.x - z.area.x));
  for (const part of sorted.toSorted((a, z) => middle(a[0]!.area) - middle(z[0]!.area))) {
    // Only the nearest lines above can be the same one.
    const line = lines.slice(-12).findLast((l) => fits(l, part));
    if (line) {
      line.push(...part);
      line.sort((a, z) => a.area.x - z.area.x);
    } else lines.push([...part]);
  }
  return lines.toSorted((a, z) => median(a.map((w) => middle(w.area))) - median(z.map((w) => middle(w.area))));
}
/** A part can also stand between two that were joined before it. */
function fits(line: ScanLine, part: ScanLine) {
  const at = part[0]!.area.x;
  const before = line.filter((w) => w.area.x < at),
    after = line.filter((w) => w.area.x >= at);
  return (!before.length || beside(before, part)) && (!after.length || beside(part, after));
}
const backwards = /[\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFC]/;
const rightToLeft = (words: ScanLine) => words.filter((w) => backwards.test(w.word.text)).length * 2 > words.length;
/** The words of a line or a cell as they are read. One that was emptied is left out. */
export function lineText(line: ScanLine) {
  let text = '',
    space = false;
  for (const { word } of rightToLeft(line) ? line.toReversed() : line) {
    if (!word.text.trim()) continue;
    text += (text && space ? ' ' : '') + word.text.trim();
    space = word.space;
  }
  return text;
}
/** Lines from the first to the last one that has a wide gap. A title or a page number around them is no part of a table. */
export function tableRange(lines: ScanLine[]) {
  const wide = (line: ScanLine) => {
    const gap = median(line.map((w) => w.area.h)) * 1.5;
    return line.some((w, i) => i > 0 && w.area.x - right(line[i - 1]!.area) >= gap);
  };
  const first = lines.findIndex(wide),
    last = lines.findLastIndex(wide);
  return last > first ? { first, last } : { first: 0, last: lines.length - 1 };
}
/**
 * The cells of these lines. A column ends where a gap goes down through all of them. A word that was emptied keeps its
 * place, and a line without a word in a column gets an empty cell there, so nothing moves into another column.
 */
export function scanTable(lines: ScanLine[]): string[][] | undefined {
  const all = lines.flat();
  if (lines.length < 2 || !all.length) return;
  const gap = median(all.map((w) => w.area.h));
  const spans = all.map(({ area }) => [area.x, right(area)] as const).sort((a, z) => a[0] - z[0]);
  const edges: number[] = [];
  let end = spans[0]![1];
  for (const [from, to] of spans) {
    if (from - end >= gap) edges.push((from + end) / 2);
    end = Math.max(end, to);
  }
  const turned = rightToLeft(all);
  const rows = lines.map((line) => {
    const cells: ScanLine[] = Array.from({ length: edges.length + 1 }, () => []);
    for (const w of line) cells[edges.filter((edge) => edge < w.area.x).length]!.push(w);
    const row = cells.map(lineText);
    return turned ? row.reverse() : row;
  });
  if (rows.flat().some((text) => text.length > 32767)) return;
  return checkedTable(rows);
}
