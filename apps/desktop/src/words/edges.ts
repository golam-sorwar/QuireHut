import { emptyEdge, emptyLine, edgeOf, papersOf } from './paper';
import { applyStyle, portion, type Mark, type Piece } from './runs';
import type { Block, Book, Edge, EdgeKind, Edges, Line, Paper } from './review';

export type Part = 'headers' | 'footers';
export type Side = keyof Line;
export const sides: Side[] = ['left', 'middle', 'right'];
/** Things a header can hold that are worked out for each page or each file. */
export const fields = {
  page: 'Page number',
  pages: 'Number of pages',
  date: 'Date',
  title: 'Title',
  file: 'File name',
  author: 'Author',
} as const;
export type Field = keyof typeof fields;
export const MOST_LINES = 12,
  MOST_LETTERS = 2000;
export const lettersIn = (edge: Edge) =>
  edge.lines.reduce((sum, l) => sum + sides.reduce((n, s) => n + l[s].reduce((m, p) => m + p.text.length, 0), 0), 0);
export const blank = (edge?: Edge) =>
  !edge || (!edge.kept && !edge.rule && !edge.watermark && edge.lines.every((l) => sides.every((s) => !l[s].length)));

/** The settings of all pages, with one section changed. */
export function withPaper(blocks: readonly Block[], setup: Paper, section: number, change: (p: Paper) => Paper): Block[] {
  let n = 0;
  const next = blocks.slice();
  for (let i = 0; i < next.length; i++) {
    const ends = next[i]!.ends;
    if (ends && n++ === section) {
      next[i] = { ...next[i]!, ends: change(ends) };
      return next;
    }
  }
  next[0] = { ...next[0]!, paper: change(next[0]!.paper ?? setup) };
  return next;
}
/** The section whose header is seen here. One that goes on with the header before it has none of its own. */
export function owner(papers: readonly Paper[], section: number, part: Part, kind: EdgeKind): number {
  for (let i = section; i > 0; i--) if (papers[i]?.[part][kind]) return i;
  return 0;
}
export function putEdge(
  blocks: readonly Block[],
  setup: Paper,
  section: number,
  part: Part,
  kind: EdgeKind,
  edge?: Edge,
): Block[] {
  return withPaper(blocks, setup, section, (p) => {
    const edges: Edges = { ...p[part] };
    if (edge) edges[kind] = edge;
    else delete edges[kind];
    return { ...p, [part]: edges };
  });
}
/** What a page of this kind shows. Without a header for even pages, the usual one is on all pages. */
export function kindsOf(paper: Paper, book?: Book): EdgeKind[] {
  return [...(paper.firstPage ? (['first'] as const) : []), 'usual', ...(book?.evenPages ? (['even'] as const) : [])];
}

const spaces = (s: string) => s.replace(/[\n\r\t\u00a0]/g, ' ');
/** The words now, with the breaks, tabs and fixed spaces that were there before. The page gives other signs for some of
 * them, and new ones do not fit in a line. */
function kept(before: string, now: string): string {
  const [a, b] = [spaces(before), spaces(now)];
  const most = Math.min(a.length, b.length);
  let from = 0,
    end = 0;
  while (from < most && a[from] === b[from]) from++;
  while (end < most - from && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  return before.slice(0, from) + b.slice(from, b.length - end) + before.slice(before.length - end);
}
/** The pieces of a part of a line after someone typed in it. Every piece on screen knows its place in the old ones. */
export function readPieces(el: Element, old: readonly Piece[]): Piece[] {
  const pieces: Piece[] = [];
  let last: Piece | undefined;
  for (const node of el.childNodes) {
    const at = node instanceof HTMLElement ? node.dataset.piece : undefined;
    const from = at === undefined ? undefined : old[+at];
    const raw = node.textContent ?? '',
      text = from ? kept(from.text, raw) : spaces(raw);
    if (from?.field) {
      if (text) pieces.push((last = from));
      continue;
    }
    if (!text) continue;
    const like = from ?? (last?.field ? { format: last.format } : last) ?? old.find((p) => !p.field);
    last = { ...(like as Piece | undefined), text };
    delete last.field;
    const before = pieces.at(-1);
    // What was typed beside a piece belongs to it.
    if (!from && before && !before.field && before.origin === last.origin)
      pieces[pieces.length - 1] = last = { ...before, text: before.text + text };
    else pieces.push(last);
  }
  return pieces;
}
/** How wide a picture in a header can be, in points of the screen. */
export const pictureSizes = [
  ['Small', 64],
  ['Medium', 128],
  ['Large', 256],
] as const;
/** The new picture of a part of a line, which can still get another size. */
export const newPicture = (pieces: readonly Piece[] = []) => pieces.find((p) => p.field === 'picture' && p.picture);
export const sized = (pieces: readonly Piece[], piece: Piece, width: number): Piece[] =>
  pieces.map((p) => (p === piece ? { ...p, picture: { ...p.picture!, width } } : p));
/** Gives a look to a part of the words. A field always gets it as a whole. */
export function stylePieces(pieces: readonly Piece[], from: number, to: number, look: Mark): Piece[] {
  if (from === to) [from, to] = [0, Infinity];
  let at = 0;
  return pieces.flatMap((p) => {
    const a = at,
      b = (at += p.text.length);
    if (b <= from || a >= to) return [p];
    if (p.field) return [{ ...p, format: { ...p.format, ...look } }];
    const block: Block = { text: p.text, locked: false, runs: [p] };
    return applyStyle(block, Math.max(0, from - a), Math.min(p.text.length, to - a), look).runs ?? [];
  });
}
/** Puts words or a field at a place of the letters. */
export function insertPiece(pieces: readonly Piece[], at: number, piece: Piece): Piece[] {
  let pos = 0;
  const before: Piece[] = [],
    after: Piece[] = [];
  for (const p of pieces) {
    const a = pos,
      b = (pos += p.text.length);
    if (b <= at) before.push(p);
    else if (a >= at || p.field) (a >= at ? after : before).push(p);
    else {
      const block: Block = { text: p.text, locked: false, runs: [p] };
      before.push(...portion(block, 0, at - a));
      after.push(...portion(block, at - a, p.text.length));
    }
  }
  const format = (before.at(-1) ?? after[0])?.format;
  return [...before, format ? { ...piece, format } : piece, ...after];
}

// ---- page numbers ----
export interface Numbers {
  part: Part;
  /** Outside is the side away from the binding. */
  side: Side | 'outside';
  look: keyof typeof numberLooks;
  format: string;
  from?: number | undefined;
  /** The first page of the document stays without a number. */
  skipFirst: boolean;
}
export const numberLooks = {
  plain: ['', ''],
  page: ['Page ', ''],
  of: ['Page ', ' of '],
  slash: ['', ' / '],
} as const;
export const numberFormats = [
  ['decimal', '1, 2, 3'],
  ['lowerRoman', 'i, ii, iii'],
  ['upperRoman', 'I, II, III'],
  ['lowerLetter', 'a, b, c'],
  ['upperLetter', 'A, B, C'],
] as const;
export function numberWord(n: number, format = 'decimal'): string {
  if (format === 'lowerLetter' || format === 'upperLetter') {
    const letter = String.fromCharCode(97 + ((n - 1) % 26)).repeat(Math.floor((n - 1) / 26) + 1);
    return format === 'lowerLetter' ? letter : letter.toUpperCase();
  }
  if (format !== 'lowerRoman' && format !== 'upperRoman') return String(n);
  let rest = n,
    out = '';
  for (const [value, sign] of [
    [1000, 'm'],
    [900, 'cm'],
    [500, 'd'],
    [400, 'cd'],
    [100, 'c'],
    [90, 'xc'],
    [50, 'l'],
    [40, 'xl'],
    [10, 'x'],
    [9, 'ix'],
    [5, 'v'],
    [4, 'iv'],
    [1, 'i'],
  ] as const)
    for (; rest >= value; rest -= value) out += sign;
  return format === 'lowerRoman' ? out : out.toUpperCase();
}
const counts = (p: Piece) => p.field === 'page' || p.field === 'pages';
/** Takes the number away together with the words that only belong to it. */
function without(zone: Piece[]): Piece[] {
  if (!zone.some(counts)) return zone;
  const words = zone.filter((p) => !p.field).map((p) => p.text);
  if (zone.every((p) => !p.field || counts(p)) && /^\s*(page)?\s*(of|\/)?\s*$/i.test(words.join(' '))) return [];
  return zone.filter((p) => !counts(p));
}
function unnumbered(edge: Edge): Edge {
  if (edge.kept || !edge.lines.some((l) => sides.some((s) => l[s].some(counts)))) return edge;
  const lines = edge.lines.map((l) => ({ left: without(l.left), middle: without(l.middle), right: without(l.right) }));
  while (lines.length && sides.every((s) => !lines.at(-1)![s].length)) lines.pop();
  return { ...edge, lines };
}
const mapEdges = (edges: Edges, change: (e: Edge, kind: EdgeKind) => Edge): Edges =>
  Object.fromEntries(Object.entries(edges).map(([kind, e]) => [kind, e && change(e, kind as EdgeKind)]));
export function eachPaper(blocks: readonly Block[], setup: Paper, change: (p: Paper, section: number) => Paper): Block[] {
  let section = 0;
  const next = blocks.map((b) => (b.ends ? { ...b, ends: change(b.ends, section++) } : b));
  next[0] = { ...next[0]!, paper: change(next[0]!.paper ?? setup, section) };
  return next;
}
/** When even pages become separate, carry over each section's running text and links to previous sections.
 * Moving numbers outside should fill unused blank parts. Turning on even pages explicitly restores them as they were. */
export function separateEven(blocks: readonly Block[], setup: Paper, outside = false): Block[] {
  const shown = (edges: Edges, i: number): Edges => {
    if (edges.even && (!outside || !blank(edges.even))) return edges;
    if (edges.usual) return { ...edges, even: edges.usual };
    if (!i) return edges;
    const { even: _, ...follows } = edges;
    return follows;
  };
  return eachPaper(blocks, setup, (p, i) => ({ ...p, headers: shown(p.headers, i), footers: shown(p.footers, i) }));
}
export function removeNumbers(blocks: readonly Block[], setup: Paper): Block[] {
  return eachPaper(blocks, setup, (p) => ({
    ...p,
    headers: mapEdges(p.headers, unnumbered),
    footers: mapEdges(p.footers, unnumbered),
  }));
}
function add(edge: Edge | undefined, side: Side, pieces: Piece[]): Edge {
  const next = { ...(edge ?? emptyEdge()) };
  if (next.kept) return next;
  const last = next.lines.at(-1);
  // Words that are already there keep their line.
  if (last && !last[side].length) next.lines = [...next.lines.slice(0, -1), { ...last, [side]: pieces }];
  else if (next.lines.length < MOST_LINES) next.lines = [...next.lines, { ...emptyLine(), [side]: pieces }];
  return next;
}
/** `was` is what holds for all pages until now. A file that was only opened has it beside the blocks. */
export function setNumbers(blocks: readonly Block[], setup: Paper, to: Numbers, was?: Book): Block[] {
  const [before, between] = numberLooks[to.look];
  const pieces: Piece[] = [
    ...(before ? [{ text: before }] : []),
    { text: '1', field: 'page' },
    ...(between ? [{ text: between }, { text: '1', field: 'pages' }] : []),
  ];
  const outside = to.side === 'outside',
    side: Side = to.side === 'outside' ? 'right' : to.side;
  let next = removeNumbers(blocks, setup);
  const held = was ?? next[0]!.book;
  if (outside && !held?.evenPages) next = separateEven(next, setup, outside);
  if (outside) next[0] = { ...next[0]!, book: { mirrored: false, ...held, evenPages: true } };
  const evenPages = outside || !!held?.evenPages;
  const all = papersOf(next, setup);
  // The choice is about the first section. One that counts in another way, such as i, ii, iii, goes on like that.
  const counted = all[0]!.numberFormat,
    format = to.format === 'decimal' ? undefined : to.format;
  next = eachPaper(next, setup, (p, i) => {
    const edges: Edges = { ...p[to.part] };
    const usual = edges.usual ?? (i ? undefined : emptyEdge());
    if (usual) edges.usual = add(usual, side, pieces);
    if (evenPages) {
      const even = edges.even ?? (i ? undefined : outside ? usual : undefined);
      if (even || !i) edges.even = add(even, outside ? 'left' : side, pieces);
    }
    const result: Paper = { ...p, [to.part]: edges };
    if (p.numberFormat === counted) result.numberFormat = format;
    if (!i) {
      result.numberFrom = to.from;
      if (to.skipFirst) {
        // The first page keeps what it shows now, only without the number.
        const now = p.firstPage ? 'first' : 'usual';
        result.firstPage = true;
        for (const part of ['headers', 'footers'] as const) {
          const kept = edgeOf(all, 0, part, now) ?? emptyEdge();
          result[part] = { ...result[part], first: kept };
        }
      } else if (p.firstPage) result[to.part] = { ...edges, first: add(edges.first, side, pieces) };
    } else if (p.firstPage && edges.first) result[to.part] = { ...edges, first: add(edges.first, side, pieces) };
    return result;
  });
  return next;
}
/** The headers and footers for even pages that a file holds without showing them. Numbers on the outside bring them
 * back as they are. */
export function unusedEven(blocks: readonly Block[], setup: Paper, book?: Book): Part[] {
  if (book?.evenPages) return [];
  const papers = papersOf(removeNumbers(blocks, setup), setup);
  return (['headers', 'footers'] as const).filter((part) => papers.some((p) => !blank(p[part].even)));
}
/** Whether a page has a header or footer here that can only be replaced as a whole, so that no number fits in. */
export const closedTo = (papers: readonly Paper[], part: Part, book?: Book) =>
  papers.some((p) => kindsOf(p, book).some((kind) => p[part][kind]?.kept));
/** Where the numbers of the document are now. */
export function numbersIn(papers: readonly Paper[], book?: Book): Numbers | undefined {
  const first = papers[0]!;
  for (const part of ['footers', 'headers'] as const) {
    const usual = first[part].usual;
    for (const line of usual?.lines ?? [])
      for (const side of sides) {
        const zone = line[side];
        if (!zone.some((p) => p.field === 'page')) continue;
        const words = zone.filter((p) => !p.field).map((p) => p.text),
          total = zone.some((p) => p.field === 'pages');
        const look = total ? (words.some((w) => w.includes('/')) ? 'slash' : 'of') : words.length ? 'page' : 'plain';
        const even = book?.evenPages && first[part].even?.lines.some((l) => l.left.some((p) => p.field === 'page'));
        return {
          part,
          side: even && side === 'right' ? 'outside' : side,
          look,
          format: first.numberFormat ?? 'decimal',
          from: first.numberFrom,
          skipFirst:
            first.firstPage && !first[part].first?.lines.some((l) => sides.some((s) => l[s].some((p) => p.field === 'page'))),
        };
      }
  }
}

// ---- watermark ----
export const watermarks = ['Draft', 'Confidential', 'Copy', 'Do not copy', 'Sample', 'Urgent'];
export const watermarkOf = (papers: readonly Paper[], section: number) =>
  edgeOf(papers, section, 'headers', 'usual')?.watermark ?? '';
/** Large words behind the text live in the header, so every kind of header of these sections gets them. */
export function setWatermark(
  blocks: readonly Block[],
  setup: Paper,
  meant: (section: number) => boolean,
  text: string,
  book?: Book,
): Block[] {
  const old = papersOf(blocks, setup);
  return eachPaper(blocks, setup, (p, i) => {
    const change = meant(i),
      // The section after a changed one must not take the words over from it.
      follows = i > 0 && meant(i - 1) && !change;
    if (!change && !follows) return p;
    const headers: Edges = { ...p.headers };
    for (const kind of kindsOf(p, book)) {
      const own = headers[kind];
      if (!own && i > 0 && change === meant(i - 1)) continue;
      const seen = own ?? edgeOf(old, i, 'headers', kind) ?? emptyEdge();
      if (follows) headers[kind] = seen;
      else if (text || seen.watermark) headers[kind] = { ...seen, watermark: text || undefined };
    }
    return { ...p, headers };
  });
}
