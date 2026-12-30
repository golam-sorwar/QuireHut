import { parse } from '@/lib/markdown/inline';
import { linkAt, write, type Linked } from '@/lib/markdown/links';
import { change, type Lines } from '@/lib/markdown/text';
import type { MdChange } from '@/bindings/MdChange';
import { shapeOf, type Text } from './shapes';

/** How wide a picture is shown, in percent of the line. */
export const widthOf = (x: Pick<Linked, 'attributes'>) => {
  const w = Number(/(?:^|\s)width="?(\d{1,3})%"?(?=\s|$)/.exec(x.attributes)?.[1]);
  return w >= 1 && w <= 100 ? w : 0;
};
const wide = (attributes: string, percent: number) =>
  [attributes.replace(/(?:^|\s)width=(?:"[^"]*"|\S*)/g, '').trim(), percent < 100 ? `width=${percent}%` : '']
    .filter(Boolean)
    .join(' ');

/** The picture that starts at a place, as it is written. */
export function pictureAt(l: Lines, start: number): Linked | null {
  const x = linkAt(l, start + 2);
  return x?.picture && x.range.start === start ? x : null;
}
const put = (x: Linked, next: Linked): MdChange => change([{ range: x.range, text: write(next) }], x.range.start);
export const resized = (x: Linked, percent: number): MdChange =>
  put(x, { ...x, attributes: wide(x.attributes, Math.max(5, Math.min(100, Math.round(percent)))) });
export const described = (x: Linked, words: string, title: string): MdChange =>
  put(x, { ...x, words: words.trim(), title: title.trim() });

/** All pictures of a line, when it holds nothing else. */
function row(t: Text, line: number): Linked[] | null {
  const s = t.l.text[line] ?? '';
  if (line < 0 || !s.trim() || shapeOf(t, line).kind !== 'text' || shapeOf(t, line).quotes) return null;
  const leaves = parse(s);
  if (leaves.some((x) => (x.kind === 'picture' ? x.marks.length : x.text.trim()))) return null;
  const out = leaves.filter((x) => x.kind === 'picture').map((x) => pictureAt(t.l, t.l.start(line) + x.at));
  return out.every((x) => x !== null) ? out : null;
}
/** Puts the pictures of a line beside those above it, all of the same width. Null where there are none above. */
export function beside(t: Text, start: number): MdChange | null {
  const line = t.l.line(start),
    own = row(t, line);
  let up = line - 1;
  while (up >= 0 && !t.l.text[up]!.trim()) up--;
  const above = own && row(t, up);
  if (!own || !above || own.length + above.length > 4) return null;
  const all = [...above, ...own],
    // A little less than their share, because there is a space between them.
    percent = Math.floor(98 / all.length),
    parts = all.map((x) => write({ ...x, attributes: wide(x.attributes, percent) })),
    from = t.l.start(up),
    picked = all.findIndex((x) => x.range.start === start);
  if (picked < 0) return null;
  const cursor = parts.slice(0, picked).reduce((at, part) => at + part.length + 1, from);
  return change([{ range: { start: from, end: t.l.start(line) + t.l.text[line]!.length }, text: parts.join(' ') }], cursor);
}
