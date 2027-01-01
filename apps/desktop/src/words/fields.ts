import { eachPaper, lettersIn, MOST_LETTERS, sides } from './edges';
import { findText } from './find';
import { linkOf, spreadsheetCopy, tableBlock } from './layout';
import { papersOf } from './paper';
import { replaceMatches, type Block, type Edge, type Edges, type Paper } from './review';
import type { Piece } from './runs';

/** These are visible placeholders in the text, not Word's automatic fields. */
const pattern = /\[\[([\p{L}\p{N}][\p{L}\p{M}\p{N} ._-]{0,63})\]\]/gu;

export function placeholder(name: string) {
  const text = `[[${name}]]`;
  return text.match(pattern)?.[0] === text ? text : '';
}
const zones = (edge: Edge) => edge.lines.flatMap((l) => sides.map((s) => l[s]));
const wordsOf = (pieces: readonly Piece[]) => pieces.map((p) => p.text).join('');
const edgesOf = (p: Paper) => [p.headers, p.footers].flatMap((all) => Object.values(all).filter((e) => !!e));
/** The words of every header and footer, also of those that are only kept. */
export const edgeWords = (blocks: readonly Block[], setup?: Paper): string[] =>
  setup
    ? papersOf(blocks, setup)
        .flatMap(edgesOf)
        .map((e) => (e.kept ? (e.shown ?? '') : zones(e).map(wordsOf).join('\n')))
    : [];
const notesOf = (b: Block) => (b.runs ?? []).flatMap((r) => [r.footnote ?? '', r.endnote ?? '']);

export function documentFields(blocks: Block[], setup?: Paper) {
  const names = new Set<string>();
  let count = 0,
    first: number | undefined;
  const look = (text: string, i?: number) => {
    for (const hit of text.matchAll(pattern)) {
      count++;
      if (i !== undefined) first ??= i;
      // Bound the size of the menu, not the number of fields that can be filled.
      if (names.size < 100) names.add(hit[1]!);
    }
  };
  blocks.forEach((block, i) => {
    if (block.hidden) return;
    look(block.text, i);
    for (const text of notesOf(block)) look(text, i);
  });
  for (const text of edgeWords(blocks, setup)) look(text);
  return { names, count, first };
}

const hits = (text: string, field: string) => text.split(field).length - 1;
/** Tables, notes, headers and footers hold a field too. They have no suggestions, so `suggest` leaves them as they are.
 * `readOnly` are the places that stay. Text in the body is not counted here. */
export function beside(blocks: readonly Block[], setup: Paper | undefined, field: string, value: string, suggest: boolean) {
  let tables = 0,
    notes = 0,
    edges = 0,
    readOnly = 0,
    problem = '';
  if (!field) return { tables, notes, edges, readOnly, problem, changes: 0, fill: (list: Block[]) => list };
  const free = (b: Block) => !b.locked && !b.hidden && b.before === undefined;
  for (const b of blocks) {
    if (b.hidden) continue;
    if (b.table && free(b) && !suggest) tables += hits(b.text, field);
    else if (b.table) readOnly += hits(b.text, field);
    const found = notesOf(b).reduce((n, text) => n + hits(text, field), 0);
    if (free(b) && !suggest) notes += found;
    else readOnly += found;
  }
  /** A zone is searched like a paragraph, as a field can go over words with two looks. */
  const zone = (pieces: Piece[]) => {
    const line: Block = { text: wordsOf(pieces), locked: false, runs: pieces };
    return { line, plan: findText([line], field, value) };
  };
  const filled = (e: Edge): Edge => {
    if (e.kept || !zones(e).some((z) => wordsOf(z).includes(field))) return e;
    return {
      ...e,
      lines: e.lines.map((l) => {
        const next = { ...l };
        for (const side of sides) {
          const { line, plan } = zone(l[side]);
          if (plan.changes) next[side] = replaceMatches(line, field, value, false, '', plan.rows[0]!.edits).runs ?? [];
        }
        return next;
      }),
    };
  };
  for (const p of setup ? papersOf(blocks, setup) : [])
    for (const e of edgesOf(p)) {
      if (e.kept) readOnly += hits(e.shown ?? '', field);
      else
        for (const pieces of zones(e)) {
          const { plan } = zone(pieces);
          if (suggest) readOnly += plan.count;
          else {
            edges += plan.changes;
            readOnly += plan.readOnly;
          }
        }
      if (!suggest && lettersIn(filled(e)) > Math.max(MOST_LETTERS, lettersIn(e)))
        problem = 'This is too long for a header or footer. Try a shorter value.';
    }
  function fill(list: Block[]): Block[] {
    if (suggest) return list;
    let next = list.map((b) => {
      if (!free(b)) return b;
      if (b.table && b.text.includes(field))
        return {
          ...b,
          ...tableBlock(
            { ...b.table, rows: b.table.rows.map((r) => r.map((c) => c.split(field).join(value))) },
            // Other values than those of the spreadsheet. The table is no longer linked to it.
            linkOf(b.table) || spreadsheetCopy(b.table) ? 'copy' : undefined,
          ),
        };
      if (!notesOf(b).some((text) => text.includes(field))) return b;
      const put = (text?: string) => text?.split(field).join(value);
      return {
        ...b,
        runs: b.runs!.map((r) => ({
          ...r,
          ...(r.footnote ? { footnote: put(r.footnote)! } : {}),
          ...(r.endnote ? { endnote: put(r.endnote)! } : {}),
        })),
      };
    });
    if (edges && setup) {
      const all = (e: Edges): Edges => Object.fromEntries(Object.entries(e).map(([kind, one]) => [kind, one && filled(one)]));
      next = eachPaper(next, setup, (p) => ({ ...p, headers: all(p.headers), footers: all(p.footers) }));
    }
    return next;
  }
  return { tables, notes, edges, readOnly, problem, changes: tables + notes + edges, fill };
}
