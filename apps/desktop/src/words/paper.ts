import type { Block, Edge, EdgeKind, Edges, Line, Paper } from './review';
import type { Piece } from './runs';

/** Twentieths of a point, as Word writes them. */
export const twips = { mm: 1440 / 25.4, cm: 1440 / 2.54, in: 1440 };
export type Unit = keyof typeof twips;
export const fromTwips = (n: number, unit: Unit) => {
  const steps = unit === 'mm' ? 10 : 100;
  return Math.round((n / twips[unit]) * steps) / steps;
};
/** Short side and long side. */
export const sizes: Record<string, [number, number]> = {
  A3: [16838, 23811],
  A4: [11906, 16838],
  A5: [8391, 11906],
  B5: [9979, 14173],
  Letter: [12240, 15840],
  Legal: [12240, 20160],
  Tabloid: [15840, 24480],
  Executive: [10440, 15120],
  'Envelope DL': [6236, 12472],
  'Envelope C5': [9184, 12984],
};
export const CUSTOM = 'Custom';
export function sizeOf(p: Paper): string {
  const short = Math.min(p.width, p.height),
    long = Math.max(p.width, p.height);
  // Programs round millimetres in their own ways.
  return Object.entries(sizes).find(([, [a, b]]) => Math.abs(a - short) <= 20 && Math.abs(b - long) <= 20)?.[0] ?? CUSTOM;
}
export const wide = (p: Paper) => p.width > p.height;

type Sides = Pick<Paper, 'top' | 'right' | 'bottom' | 'left'>;
export const margins: Record<string, Sides & { mirrored?: boolean }> = {
  Normal: { top: 1440, right: 1440, bottom: 1440, left: 1440 },
  Narrow: { top: 720, right: 720, bottom: 720, left: 720 },
  Medium: { top: 1440, right: 1080, bottom: 1440, left: 1080 },
  Wide: { top: 1440, right: 2880, bottom: 1440, left: 2880 },
  Mirrored: { top: 1440, right: 1440, bottom: 1440, left: 1800, mirrored: true },
};
export const marginsOf = (p: Paper, mirrored: boolean) =>
  Object.entries(margins).find(
    ([, m]) => m.top === p.top && m.right === p.right && m.bottom === p.bottom && m.left === p.left && !!m.mirrored === mirrored,
  )?.[0] ?? CUSTOM;

/** 20 mm. Words need at least this much room. */
export const LEAST = 1134;
/** Why these settings are not possible, in the words of the person. */
export function wrong(p: Paper): string {
  const numbers = [p.width, p.height, p.top, p.right, p.bottom, p.left, p.binding, p.head, p.foot, p.gap];
  if (!numbers.every(Number.isFinite)) return 'Fill in every number.';
  if ([p.width, p.height].some((n) => n < 720 || n > 31680)) return 'The paper can be from 13 to 558 mm wide and high.';
  if ([p.right, p.left, p.binding, p.head, p.foot, p.gap].some((n) => n < 0)) return 'Numbers below zero are not possible here.';
  const room = p.width - p.left - p.right - p.binding;
  if (room < LEAST) return 'Left and right leave less than 20 mm for the text. Make them smaller.';
  if (p.height - Math.abs(p.top) - Math.abs(p.bottom) < LEAST)
    return 'Top and bottom leave less than 20 mm for the text. Make them smaller.';
  if (p.columns > 1 && (room - p.gap * (p.columns - 1)) / p.columns < 720)
    return 'The columns are too narrow. Use fewer columns or less room between them.';
  return '';
}

export const emptyEdge = (): Edge => ({ lines: [], rule: false, kept: false });
export const emptyLine = (): Line => ({ left: [], middle: [], right: [] });
export const plainPaper = (): Paper => ({
  width: 11906,
  height: 16838,
  ...margins.Normal!,
  binding: 0,
  head: 720,
  foot: 720,
  columns: 1,
  gap: 720,
  divided: false,
  firstPage: false,
  headers: {},
  footers: {},
});

const STANDARD = 'words.paper';
/** The pages that this person wants for new documents. */
export function standardPaper(): Paper | undefined {
  const paper = plainPaper();
  try {
    const kept = JSON.parse(localStorage.getItem(STANDARD) ?? 'null') as Partial<Paper> | null;
    if (!kept) return;
    // Only what is known, so that nothing in the store can reach a document by itself.
    for (const key of ['width', 'height', 'top', 'right', 'bottom', 'left', 'binding', 'head', 'foot', 'columns', 'gap'] as const)
      if (typeof kept[key] === 'number') paper[key] = kept[key];
    paper.divided = kept.divided === true;
    return wrong(paper) ? undefined : paper;
  } catch {
    return;
  }
}
export function keepStandard(p: Paper) {
  const { width, height, top, right, bottom, left, binding, head, foot, columns, gap, divided } = p;
  localStorage.setItem(
    STANDARD,
    JSON.stringify({ width, height, top, right, bottom, left, binding, head, foot, columns, gap, divided }),
  );
}

// ---- sections ----
/** The papers of all sections in the order of the text. The last one is held by the first block. */
export function papersOf(blocks: readonly Block[], setup: Paper): Paper[] {
  return [...blocks.flatMap((b) => (b.ends ? [b.ends] : [])), blocks[0]?.paper ?? setup];
}
/** The number of the section a block is in. */
export function sectionAt(blocks: readonly Block[], index: number): number {
  let n = 0;
  for (let i = 0; i < index; i++) if (blocks[i]!.ends) n++;
  return n;
}
/** A part that a section does not have goes on from the section before. */
export function edgeOf(papers: readonly Paper[], section: number, part: 'headers' | 'footers', kind: EdgeKind): Edge | undefined {
  for (let i = section; i >= 0; i--) {
    const edge = papers[i]?.[part][kind];
    if (edge) return edge;
  }
}
type Change = Partial<Paper>;
export type Scope = 'all' | 'section' | 'here';
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
export function changed(from: Paper, to: Paper): Change {
  const keys = new Set([...Object.keys(from), ...Object.keys(to)] as (keyof Paper)[]);
  return Object.fromEntries([...keys].filter((k) => !same(from[k], to[k])).map((k) => [k, to[k]]));
}
function put(p: Paper, change: Change, from: Paper, to: Paper): Paper {
  const next = { ...p, ...change };
  // Another size does not turn a page that lies the other way.
  if (change.width !== undefined || change.height !== undefined) {
    const lies = wide(from) === wide(to) ? wide(p) : wide(to);
    const sides = [to.width, to.height].sort((a, b) => a - b) as [number, number];
    [next.width, next.height] = lies ? [sides[1], sides[0]] : sides;
  }
  return next;
}
/** The document with changed pages. Only what the person changed goes to the other sections. `apart` tells whether the
 * file has something else than a paragraph here, such as a cover page. No section can end in it. */
export function setPaper(
  blocks: Block[],
  setup: Paper,
  index: number,
  scope: Scope,
  to: Paper,
  apart: (b: Block) => boolean = () => false,
): Block[] {
  const papers = papersOf(blocks, setup),
    here = sectionAt(blocks, index),
    from = papers[here]!;
  const change = changed(from, to);
  const next = blocks.slice();
  let section = 0;
  const apply = (p: Paper, i: number) => {
    const meant = scope === 'all' || (scope === 'section' ? i === here : i >= here);
    if (!meant) return p;
    const result = put(p, change, from, to);
    // What stands in the header of this section stays its own.
    if (i !== here) Object.assign(result, { headers: p.headers, footers: p.footers });
    return result;
  };
  let first = 0;
  for (let i = 0; i < index; i++) if (blocks[i]!.ends) first = i + 1;
  const cut = scope === 'here' && index > first;
  const all = papers.map((p) => apply(p, section++));
  if (cut)
    // The new section begins on a new page, goes on with the numbers, and has the headers of the one before.
    all[here] = { ...all[here]!, start: undefined, numberFrom: undefined, headers: {}, footers: {} };
  section = 0;
  for (let i = 0; i < next.length; i++) if (next[i]!.ends) next[i] = { ...next[i]!, ends: all[section++]! };
  next[0] = { ...next[0]!, paper: all.at(-1)! };
  if (cut) {
    const before = next[index - 1]!;
    if (before.table || before.picture || before.contents || apart(before))
      next.splice(index, 0, { text: '', locked: false, ends: from });
    else next[index - 1] = { ...before, ends: from };
  }
  return next;
}
const kinds = ['usual', 'first', 'even'] as const;
/** When the end of a section goes away, its text joins the next one. A header that the next one only took over from there
 * would go too, so it becomes its own. */
export function joined(before: readonly Block[], after: Block[], setup: Paper): Block[] {
  if (!before.some((b) => b.ends)) return after;
  const old = papersOf(before, setup),
    now = papersOf(after, setup);
  if (now.length >= old.length) return after;
  const next = after.slice();
  const holders = next.flatMap((b, i) => (b.ends ? [i] : []));
  now.forEach((p, n) => {
    const was = old.indexOf(p),
      prior = n ? old.indexOf(now[n - 1]!) : -1;
    if (was < 0 || was - prior < 2) return;
    const own = (part: 'headers' | 'footers'): Edges => {
      const edges = { ...p[part] };
      for (const kind of kinds) edges[kind] ??= edgeOf(old, was, part, kind);
      return edges;
    };
    const full = { ...p, headers: own('headers'), footers: own('footers') };
    if (n < holders.length) next[holders[n]!] = { ...next[holders[n]!]!, ends: full };
    else next[0] = { ...next[0]!, paper: full };
  });
  return next;
}

// ---- copies of an older window ----
interface OldPaper {
  size: string;
  landscape: boolean;
  margin: number;
  header: string;
  footer: string;
  numbers: boolean;
}
const isOld = (p: object): p is OldPaper => 'size' in p && 'margin' in p;
function modern(old: OldPaper, setup?: Paper): Paper {
  const [short, long] = sizes[old.size] ?? sizes.A4!,
    m = Math.round(old.margin * twips.mm);
  const edge = (text: string, number: boolean): Edges => {
    const left: Piece[] = text ? [{ text: text + (number ? '  ' : '') }] : [];
    if (number) left.push({ text: '1', field: 'page' });
    return left.length ? { usual: { ...emptyEdge(), lines: [{ ...emptyLine(), left }] } } : {};
  };
  return {
    ...(setup ?? plainPaper()),
    width: old.landscape ? long : short,
    height: old.landscape ? short : long,
    ...{ top: m, right: m, bottom: m, left: m },
    headers: edge(old.header, false),
    footers: edge(old.footer, old.numbers),
  };
}
/** An unsaved copy from before the pages had all these settings. */
export function modernBlocks(blocks: Block[], setup?: Paper): Block[] {
  const first = blocks[0] as (Block & { section?: OldPaper }) | undefined;
  const old = first?.section ?? first?.paper;
  if (!first || !old || !isOld(old)) return blocks;
  const next: Block & { section?: OldPaper } = { ...first, paper: modern(old, setup) };
  delete next.section;
  return [next, ...blocks.slice(1)];
}
