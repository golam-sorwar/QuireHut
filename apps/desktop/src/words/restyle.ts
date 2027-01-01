import { heading, headingSize, type Appearance } from './layout';
import type { Block, Look, Styling, Visuals } from './review';

const within = (n: number, least: number, most: number) => (n >= least && n <= most ? n : undefined);
const twips = (points: number | undefined, least: number, most: number) =>
  points === undefined ? undefined : within(Math.round(points * 20), least, most);

/** A look as this program can write it. What a Word copy could not hold is left out. */
export function toAppearance(look: Look = {}): Appearance {
  const line = /^\d+(\.\d+)?$/.test(look.lineHeight ?? '') ? Math.round(Number(look.lineHeight) * 240) : 0;
  const all: { [K in keyof Appearance]: Appearance[K] | undefined } = {
    bold: look.bold,
    italic: look.italic,
    underline: look.underline,
    strike: look.strike,
    font: look.font && look.font.length <= 96 && /^[\p{L}\p{N} _-]+$/u.test(look.font) ? look.font : undefined,
    size: look.sizePt === undefined ? undefined : within(Math.round(look.sizePt * 2) / 2, 6, 96),
    color: /^#?[0-9a-f]{6}$/i.test(look.color ?? '') ? look.color!.replace('#', '').toUpperCase() : undefined,
    align: (['left', 'right', 'center', 'both'] as const).find((a) => a === look.align),
    spacing: within(line, 120, 960),
    indent: twips(look.indentLeftPt, 0, 5760),
    right: twips(look.indentRightPt, 0, 5760),
    first: twips(look.indentFirstPt, -5760, 5760),
    before: twips(look.spaceBeforePt, 0, 1440),
    after: twips(look.spaceAfterPt, 0, 1440),
  };
  return Object.fromEntries(Object.entries(all).filter(([, v]) => v !== undefined));
}
/** What a paragraph or its words say themselves. A size there has whole points only, and `look` knows the half of 10.5. */
export function exact(format: Appearance = {}, look?: Look): Appearance {
  const size = toAppearance(look).size;
  return size !== undefined && format.size === Math.floor(size) ? { ...format, size } : format;
}
/** The styles that can be changed here, by heading level. */
export const levels = [0, 1, 2, 3, 4, 5, 6] as const;
/** The styles of a document, ready to be used in another one. */
export function stylingOf(styles: Visuals | undefined): Styling {
  const out: Styling = {};
  for (const level of levels) {
    const look = toAppearance(level ? styles?.headings?.[level] : styles?.normal);
    if (Object.keys(look).length) out[level] = look;
  }
  return out;
}
/** What a style says now. A heading that the document has no style for looks like a new one here. */
export function styleNow(blocks: readonly Block[], styles: Visuals | undefined, level: number): Appearance {
  const known = level ? styles?.headings?.[level] : styles?.normal;
  const base = known ? toAppearance(known) : level ? { bold: true, size: headingSize(level) } : {};
  return { ...base, ...blocks[0]?.styling?.[level] };
}
/** Puts new looks into the styles. A paragraph that has a look of its own keeps it. */
export function restyled(blocks: readonly Block[], wanted: Styling, styles: Visuals | undefined): Block[] {
  const old = blocks[0]?.styling ?? {},
    next = { ...old };
  for (const [level, look] of Object.entries(wanted))
    next[+level] = Object.fromEntries(Object.entries({ ...old[+level], ...look }).filter(([, v]) => v != null));
  // Without a style, a heading had its look beside its words. From now on it follows the style.
  const fresh = (level = 0) => !!level && !!wanted[level] && !styles?.headings?.[level] && !old[level];
  const list = blocks.map((b) => (!b.locked && fresh(b.heading) ? heading(b, b.heading!, true) : b));
  if (list[0]) list[0] = { ...list[0], styling: next };
  return list;
}
