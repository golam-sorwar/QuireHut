import type { Block } from './review';

const breaks = /\r\n?|[\v\f\u0085\u2028\u2029]/g;
// Word files cannot hold these. Half of a letter pair is one of them.
const bad = /[\0-\x08\x0e-\x1f\x7f-\x9f\ufffe\uffff]|\p{Cs}/gu;
/** Words from anywhere, as a Word file can hold them. A line break of another program stays a line break. */
export const words = (text: string): string => text.replace(breaks, '\n').replace(bad, '');
/** A clipboard often ends with a row separator. A selected passage keeps every line. */
export function incomingLines(text: string, source: 'clipboard' | 'selection'): string[] {
  if (text.length > 2_000_000) return [];
  const rows = text.split(/\r\n?|\n/, 10_002);
  if (source === 'clipboard' && rows.length > 1 && rows.at(-1) === '') rows.pop();
  return rows.length <= 10_000 ? rows.map(words) : [];
}
const line = (text: string) => words(text).replace(/\n/g, ' ');
const seen = new WeakSet<Block>();

/** The same block when there is nothing to clean. Each one is looked at once. */
export function clean(b: Block): Block {
  if (seen.has(b)) return b;
  let next = b;
  if (!b.locked) {
    const text = words(b.text);
    if (b.table) {
      const rows = b.table.rows.map((r) => r.map((c) => words(c).replace(/\t/g, ' ')));
      if (rows.some((r, i) => r.some((c, j) => c !== b.table!.rows[i]![j])))
        next = { ...b, table: { ...b.table, rows }, text: rows.map((r) => r.join('\t')).join('\n') };
    } else if (text !== b.text) {
      const runs = b.runs?.map((r) => ({ ...r, text: words(r.text) }));
      next = { ...b, text: runs ? runs.map((r) => r.text).join('') : text, ...(runs ? { runs } : {}) };
    }
    for (const key of ['footnote', 'endnote'] as const) {
      if (b.runs?.some((r) => r[key] && line(r[key]) !== r[key]))
        next = { ...next, runs: next.runs!.map((r) => (r[key] ? { ...r, [key]: line(r[key]) } : r)) };
    }
    if (b.picture && line(b.picture.description) !== b.picture.description)
      next = { ...next, picture: { ...b.picture, description: line(b.picture.description) } };
    if (b.comment && words(b.comment) !== b.comment) next = { ...next, comment: words(b.comment) };
  }
  seen.add(next);
  return next;
}
