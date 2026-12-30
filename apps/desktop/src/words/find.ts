import { words } from './clean';
import { paragraph } from './layout';
import type { Block } from './review';
import { note, type Span } from './runs';

/** Search only literal text. Unicode case folding keeps the offsets in the original paragraph. */
function literal(query: string, matchCase: boolean, whole: boolean) {
  const escaped = query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const word = '[\\p{L}\\p{N}\\p{M}_]';
  return new RegExp(whole ? `(?<!${word})${escaped}(?!${word})` : escaped, matchCase ? 'gu' : 'giu');
}

/** Walk the runs once in document order. A replacement must not swallow a note,
 * copy a link onto unrelated words, or turn a field into plain text. */
function editable(block: Block) {
  const runs = block.runs ?? [];
  let i = 0,
    end = runs[0]?.text.length ?? 0;
  return (from: number, to: number) => {
    if (!paragraph(block) || block.hidden) return false;
    if (!runs.length) return true;
    while (i < runs.length && end <= from) end += runs[++i]?.text.length ?? 0;
    const link = runs[i]?.link;
    for (let j = i, last = end; j < runs.length; last += runs[++j]?.text.length ?? 0) {
      const piece = runs[j]!;
      if (piece.field || piece.picture || note(piece) || piece.link !== link) return false;
      if (last >= to) return true;
    }
    return false;
  };
}

interface Matches {
  i: number;
  block: Block;
  hits: number[];
  edits: number[];
}

/** Keep offsets, not copies of the paragraph for every hit. The same offsets drive the preview and the edit. */
export function findText(blocks: Block[], query: string, replacement: string, matchCase = true, whole = false, range?: Span) {
  const rows: Matches[] = [];
  let count = 0,
    readOnly = 0,
    changes = 0,
    problem = '';
  if (query.length > 4096 || replacement.length > 4096 || words(query) !== query || words(replacement) !== replacement)
    problem = 'Use up to 4,096 characters of plain text.';
  if (query && !problem) {
    const pattern = literal(query, matchCase, whole);
    const encoder = new TextEncoder();
    const added = encoder.encode(replacement).length;
    const size = encoder.encode(query).length;
    let total = 0;
    blocks.forEach((block, i) => {
      total += encoder.encode(block.text).length;
      if (block.hidden || (range && (i < range.start || i > range.end))) return;
      const to = range?.end === i ? range.to : block.text.length;
      pattern.lastIndex = range?.start === i ? range.from : 0;
      const canChange = editable(block);
      const hits: number[] = [];
      // Most hits can change, so keep a second list only when some must be skipped.
      let edits = hits;
      for (let hit = pattern.exec(block.text); hit && pattern.lastIndex <= to; hit = pattern.exec(block.text)) {
        const allowed = canChange(hit.index, pattern.lastIndex);
        if (!allowed) readOnly++;
        if (allowed && hit[0] !== replacement) {
          if (edits !== hits) edits.push(hit.index);
          total += added - (hit[0] === query ? size : encoder.encode(hit[0]).length);
        } else if (edits === hits) edits = hits.slice();
        hits.push(hit.index);
      }
      if (hits.length) rows.push({ block, i, hits, edits });
      count += hits.length;
      changes += edits.length;
    });
    if (total > 2 << 20) problem = 'This would make the document too large. Try a shorter replacement.';
  }
  return { rows, count, readOnly, changes, problem, query, replacement, matchCase, whole };
}

export const pageSize = 10;
/** A short page of contexts, even when thousands of hits share one long paragraph. */
export function contexts(plan: ReturnType<typeof findText>, kind: 'hits' | 'edits', page: number) {
  const entries = [];
  let skip = page * pageSize;
  for (const row of plan.rows) {
    const positions = row[kind];
    if (skip >= positions.length) {
      skip -= positions.length;
      continue;
    }
    const { text } = row.block;
    for (const at of positions.slice(skip, skip + pageSize - entries.length)) {
      const end = at + plan.query.length;
      entries.push({
        i: row.i,
        at,
        before: text.slice(Math.max(at - 32, 0), at),
        text: text.slice(at, end),
        after: text.slice(end, end + 32),
      });
    }
    if (entries.length === pageSize) break;
    skip = 0;
  }
  return entries;
}
