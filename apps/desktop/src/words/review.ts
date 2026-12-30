import { words } from './clean';
import { typed, type Piece } from './runs';
import type { Appearance, Grid, Picture } from './layout';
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
  runs?: Record<number, Look>;
  table?: TableLook;
  /** A page break stands in this paragraph, so the page ends with it. */
  turns?: boolean;
  /** The paragraph holds nothing else, so it can go away with its page break. */
  alone?: boolean;
  /** It is no paragraph but a table, or a box such as a cover page. A section can only end behind it. */
  apart?: boolean;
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
  blocks?: (BlockLook | null)[];
  /** The rooms below and above two paragraphs are added. Usually only the larger one counts. */
  added?: boolean;
}
export interface Review {
  setup?: Paper;
  book?: Book;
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
export function replaceMatches(block: Block, query: string, value: string, suggest: boolean, author: string): Block {
  if (!query || query === value || block.locked || block.table || block.picture) return block;
  let match = block.text.indexOf(query);
  if (match < 0) return block;
  if (!block.runs?.length)
    return edit(
      block,
      block.text.replaceAll(query, () => value),
      suggest,
      author,
    );
  let start = 0,
    cursor = 0;
  const runs = block.runs.flatMap((piece) => {
    const end = start + piece.text.length;
    let text = '';
    while (match >= 0 && match < end) {
      text += block.text.slice(cursor, match) + value;
      cursor = match + query.length;
      match = block.text.indexOf(query, cursor);
    }
    text += block.text.slice(cursor, end);
    cursor = Math.max(cursor, end);
    start = end;
    return text ? [{ ...piece, text }] : [];
  });
  const result = { ...block, text: runs.map((p) => p.text).join(''), runs: runs.length ? runs : undefined };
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
/** Only offer aligned paragraph changes. Refuse ambiguous insertions, protected
 * differences and collisions with pending review, instead of guessing at matches. */
export function compare(current: Block[], older: Block[], author = 'Reviewer'): Block[] | undefined {
  if (
    current.length !== older.length ||
    current.some(
      (b, i) =>
        (b.before !== undefined && b.before !== older[i]!.text && b.text !== older[i]!.text) ||
        b.locked !== older[i]!.locked ||
        ((b.table || b.picture || older[i]!.table || older[i]!.picture) && b.text !== older[i]!.text) ||
        !b.contents !== !older[i]!.contents ||
        b.heading !== older[i]!.heading ||
        (b.locked && b.text !== older[i]!.text),
    )
  )
    return;
  return current.map((b, i) =>
    b.before !== undefined || b.text === older[i]!.text
      ? b
      : { ...b, before: older[i]!.text, date: b.date ?? new Date().toISOString(), author: b.author ?? author },
  );
}
