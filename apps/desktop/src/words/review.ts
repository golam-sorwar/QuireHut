import { words } from './clean';
import { findText } from './find';
import { note, typed, type Piece } from './runs';
import { paragraph, type Appearance, type Grid, type Picture } from './layout';
/** The pages of one section. All sizes are twentieths of a point, as Word writes them. */
export interface Paper {
  /** The section of the file it comes from. What is not listed here is copied from it. */
  origin?: number;
  width: number;
  height: number;
  /** Below zero at the top or bottom, a long header does not move the text. */
  top: number;
  right: number;
  bottom: number;
  left: number;
  binding: number;
  /** From the edge of the paper to the header and to the footer. */
  head: number;
  foot: number;
  columns: number;
  gap: number;
  divided: boolean;
  vertical?: string | undefined;
  border?: { style: string; width: number; color: string } | undefined;
  start?: string | undefined;
  numberFrom?: number | undefined;
  numberFormat?: string | undefined;
  /** The first page of the section has a header and a footer of its own. */
  firstPage: boolean;
  headers: Edges;
  footers: Edges;
}
export type EdgeKind = 'usual' | 'first' | 'even';
export type Edges = Partial<Record<EdgeKind, Edge | undefined>>;
export interface Line {
  left: Piece[];
  middle: Piece[];
  right: Piece[];
}
/** A header or a footer. */
export interface Edge {
  part?: string;
  lines: Line[];
  /** A line between it and the text. */
  rule: boolean;
  watermark?: string | undefined;
  /** It has something that is not changed here. `shown` are its words. */
  kept: boolean;
  shown?: string;
}
/** What a file says about itself beside its text. `custom` counts details of other programs. */
export interface About {
  title: string;
  subject: string;
  author: string;
  keywords: string;
  category: string;
  remarks: string;
  changedBy: string;
  company: string;
  manager: string;
  custom: number;
}
/** New looks of the paragraph styles, by heading level. 0 is the usual text. */
export type Styling = Record<number, Appearance>;
/** What holds for all pages. */
export interface Book {
  color?: string | undefined;
  mirrored: boolean;
  evenPages: boolean;
}
export interface Block {
  source?: number;
  /** The paragraph of the file whose style and settings this new one has. */
  like?: number;
  origin?: number;
  runs?: Piece[];
  beforeRuns?: Piece[];
  /** A section ends with this paragraph. These are its pages. */
  ends?: Paper;
  /** `id` is the list of the file. Lines with the same one are counted together. */
  list?: { kind: 'number' | 'bullet'; level: number; id?: number };
  /** The pages of the last section and of the whole document live on block zero, to share undo and previews. */
  paper?: Paper;
  book?: Book;
  about?: About;
  styling?: Styling;
  text: string;
  locked: boolean;
  hidden?: boolean;
  heading?: number;
  format?: Appearance;
  table?: Grid;
  picture?: Picture;
  /** A list of the headings up to this level. Its lines are never text of their own. */
  contents?: { title: string; levels: number };
  before?: string;
  date?: string;
  comment?: string;
  author?: string;
}
/** The first block holds these for the whole document. */
export const wholeDocument = ['paper', 'book', 'about', 'styling'] as const;
export interface BorderLook {
  widthPt: number;
  color: string;
  style: 'solid' | 'dotted' | 'dashed' | 'double' | string;
}
export interface Look {
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
  caps?: boolean;
  smallCaps?: boolean;
  vertAlign?: 'super' | 'sub' | string;
  font?: string;
  sizePt?: number;
  /** Pairs of letters move together from this size on, and never at 0. */
  kernPt?: number;
  /** Room added between letters. */
  spacingPt?: number;
  color?: string;
  highlight?: string;
  shading?: string;
  align?: 'left' | 'right' | 'center' | 'both' | string;
  /** The paragraph runs from right to left. */
  rtl?: boolean;
  lineHeight?: string;
  /** The line height is the least one. Large letters get more. */
  lineLeast?: boolean;
  /** Where a page may end: the paragraph stays with the next one, its lines stay together, or its first and last line may
   * stand alone. */
  keepNext?: boolean;
  keepLines?: boolean;
  widow?: boolean;
  /** No room between paragraphs of this style. */
  contextual?: boolean;
  spaceBeforePt?: number;
  spaceAfterPt?: number;
  indentLeftPt?: number;
  indentRightPt?: number;
  indentFirstPt?: number;
  borderTop?: BorderLook;
  borderRight?: BorderLook;
  borderBottom?: BorderLook;
  borderLeft?: BorderLook;
  borderSpacePt?: number;
}
export interface CellLook {
  shading?: string;
  borderTop?: BorderLook;
  borderRight?: BorderLook;
  borderBottom?: BorderLook;
  borderLeft?: BorderLook;
  paddingPt?: [number, number, number, number];
  valign?: 'top' | 'middle' | 'bottom' | string;
  text?: Look;
}
export interface TableLook {
  widths?: number[];
  cells?: CellLook[][];
}
export interface BlockLook {
  para?: Look;
  /** A fixed or minimum line height written directly on this paragraph. */
  lineTwips?: number;
  runs?: Record<number, Look>;
  table?: TableLook;
  /** A page break stands in this paragraph, so the page ends with it. */
  turns?: boolean;
  /** The paragraph holds nothing else, so it can go away with its page break. */
  alone?: boolean;
  /** It is no paragraph but a table, or a box such as a cover page. A section can only end behind it. */
  apart?: boolean;
  /** Something of the block before it, such as a bookmark, goes on here. */
  tied?: boolean;
  /** It holds a picture that is not shown: the pictures are too large together, or this cannot draw it. */
  unseen?: 'room' | 'kind';
}
export interface PageLook {
  widthPt: number;
  heightPt: number;
  marginPt: [number, number, number, number];
  background?: string;
}
export interface Visuals {
  page?: PageLook;
  normal?: Look;
  /** The headings that have a style in this document. */
  headings?: Record<number, Look>;
  /** The levels whose style cannot be changed here. 0 is the usual text. */
  fixed?: number[];
  blocks?: (BlockLook | null)[];
  /** The rooms below and above two paragraphs are added. Usually only the larger one counts. */
  added?: boolean;
}
export interface Review {
  setup?: Paper;
  book?: Book;
  about?: About;
  blocks: Block[];
  revision: string;
  comments: boolean;
  notes?: { author: string; index: number | null; date?: string; text: string }[];
  styles?: Visuals;
}
export function edit(block: Block, text: string, suggest: boolean, author = 'Reviewer'): Block {
  text = words(text);
  if (block.locked || block.table || block.picture || block.text === text) return block;
  return track(block, typed(block, text), suggest, author);
}
/** Walk the matches and the inline pieces in order. A match can extend into the next
 * piece. Its replacement inherits the formatting of its first letter. */
export function replaceMatches(
  block: Block,
  query: string,
  value: string,
  suggest: boolean,
  author: string,
  offsets?: number[],
): Block {
  if (!offsets) {
    const found = findText([block], query, value);
    if (found.problem) return block;
    offsets = found.rows[0]?.edits;
  }
  if (!offsets?.length) return block;
  const matches = offsets;
  let start = 0,
    i = 0,
    cursor = 0;
  const runs = (block.runs?.length ? block.runs : [{ text: block.text }]).flatMap((piece) => {
    const end = start + piece.text.length;
    let text = '';
    while (i < matches.length && matches[i]! < end) {
      const match = matches[i++]!;
      text += block.text.slice(cursor, match) + value;
      cursor = match + query.length;
    }
    text += block.text.slice(cursor, end);
    cursor = Math.max(cursor, end);
    start = end;
    return text || !piece.text ? [{ ...piece, text }] : [];
  });
  const result = { ...block, text: runs.map((p) => p.text).join('') };
  if (block.runs?.length) result.runs = runs.length ? runs : undefined;
  return track(block, result, suggest, author);
}
export function track(block: Block, out: Block, suggest: boolean, author: string) {
  if (suggest && out.before === undefined) {
    out.before = block.text;
    if (block.runs) out.beforeRuns = block.runs;
    out.author = author;
    out.date = new Date().toISOString();
  }
  if (out.before === out.text) return resolve(out, true);
  return out;
}
export function resolve(block: Block, accept: boolean): Block {
  const out = { ...block };
  if (!accept && out.before !== undefined) {
    const prior = typed(out, out.before);
    out.text = out.before;
    out.runs = out.beforeRuns ?? prior.runs;
  }
  delete out.beforeRuns;
  delete out.before;
  if (!out.comment) {
    delete out.date;
    delete out.author;
  }
  return out;
}
export interface Move {
  from: number;
  to: number;
}
/** A paragraph that the earlier copy has and this one has not, with the place its words go back to. */
export interface Cut {
  /** Where the paragraph stood in the earlier copy. */
  from: number;
  /** Where its words are added back into this copy, counted in this copy. */
  at: number;
  text: string;
}
export interface Tracked {
  moves: Move[];
  /** Paragraphs of this copy that the earlier one does not have, by their place here. */
  added: number[];
  removed: Cut[];
}
/** Count the whole document, including identical lines that stayed in place. */
function positions(blocks: Block[]) {
  const at = new Map<string, number>();
  blocks.forEach(({ text }, i) => at.set(text, at.has(text) ? -1 : i));
  return at;
}
/** How often each wording appears, so a lone match can be told from a repeated one. */
function tally(blocks: Block[]) {
  const at = new Map<string, number>();
  for (const { text } of blocks) at.set(text, (at.get(text) ?? 0) + 1);
  return at;
}
/** Only a complete rearrangement of unique paragraphs is a move. A one-sided
 * match could instead be an insertion or deletion that shifted the rest. */
export function compare(current: Block[], older: Block[]) {
  const mismatch = 'The paragraphs do not line up. Choose a copy with the same structure and protected content.';
  const moves: Move[] = [],
    changes: { i: number; text: string }[] = [];
  if (current.length !== older.length) {
    // The copies do not line up paragraph by paragraph. Every paragraph still has to be
    // told apart by its words alone: a wording that appears once in each copy has moved,
    // one that the other copy lacks is new or missing. Anything repeated stays unclear.
    const here = tally(current),
      there = tally(older),
      place = new Map(older.map((b, j) => [b.text, j] as const));
    const used = new Set<number>(),
      same = new Set<number>(),
      added: number[] = [],
      removed: Cut[] = [];
    for (const [i, b] of current.entries()) {
      const prior = older[i];
      if (prior && b.text === prior.text) {
        if (
          b.locked !== prior.locked ||
          !!b.table !== !!prior.table ||
          !!b.picture !== !!prior.picture ||
          !!b.contents !== !!prior.contents ||
          b.heading !== prior.heading
        )
          return mismatch;
        used.add(i);
        same.add(i);
        continue;
      }
      const count = here.get(b.text) ?? 0,
        before = there.get(b.text) ?? 0;
      if (count === 1 && before === 1) {
        const from = place.get(b.text)!,
          other = older[from]!;
        if (!paragraph(b) || b.hidden || other.hidden) return mismatch;
        if (b.heading !== other.heading || !b.text.trim() || b.before !== undefined || other.before !== undefined)
          return mismatch;
        used.add(from);
        moves.push({ from, to: i });
        continue;
      }
      if (!before) {
        if (!paragraph(b) || b.hidden) return mismatch;
        added.push(i);
        continue;
      }
      return `Repeated text makes paragraph ${i + 1} unclear. Check the two copies separately.`;
    }
    for (const [j, prior] of older.entries()) {
      if (used.has(j)) continue;
      if (!paragraph(prior) || prior.hidden) return mismatch;
      // Everything that is left stands after the paragraphs that kept or took its earlier neighbours' places.
      removed.push({
        from: j,
        at: [...same].filter((i) => i < j).length + moves.filter((m) => m.from < j).length,
        text: prior.text,
      });
    }
    return { changes, moves, added, removed };
  }
  const now = positions(current),
    then = positions(older);
  for (const [i, b] of current.entries()) {
    const prior = older[i]!;
    if (
      b.locked !== prior.locked ||
      !!b.table !== !!prior.table ||
      !!b.picture !== !!prior.picture ||
      !!b.contents !== !!prior.contents
    )
      return mismatch;
    if (b.text === prior.text) {
      if (b.heading !== prior.heading) return mismatch;
      continue;
    }
    if (!paragraph(b) || b.hidden || prior.hidden) return mismatch;
    const from = then.get(b.text),
      to = now.get(prior.text);
    if (from === -1 || to === -1 || now.get(b.text) === -1 || then.get(prior.text) === -1)
      return `Repeated text makes paragraph ${i + 1} unclear. Check the two copies separately.`;
    if (from !== undefined || to !== undefined) {
      if (
        from === undefined ||
        to === undefined ||
        !b.text.trim() ||
        b.heading !== older[from]!.heading ||
        b.before !== undefined ||
        prior.before !== undefined
      )
        return mismatch;
      moves.push({ from, to: i });
      continue;
    }
    if (b.heading !== prior.heading) return mismatch;
    if (b.before === prior.text) continue;
    if (b.before !== undefined || prior.before !== undefined) return 'Review existing suggestions before comparing these copies.';
    if ([b, prior].some((p) => p.runs?.some((r) => note(r) || r.link || r.field || r.picture)))
      return `Paragraph ${i + 1} contains more than text. Check the two copies separately.`;
    changes.push({ i, text: prior.text });
  }
  return { changes, moves, added: [], removed: [] };
}
