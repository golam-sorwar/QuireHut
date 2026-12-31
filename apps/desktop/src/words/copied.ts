import type { CopyReport } from '@/components/SavedCopy.vue';
import { papersOf } from './paper';
import type { About, Block, Review } from './review';

const kinds = [
  ['paragraph', 'paragraphs', (b: Block) => !b.table && !b.picture && !b.contents && !!b.text.trim()],
  ['table', 'tables', (b: Block) => !!b.table],
  ['picture', 'pictures', (b: Block) => !!b.picture],
  ['contents list', 'contents lists', (b: Block) => !!b.contents],
  ['protected part', 'protected parts', (b: Block) => b.locked && !b.table && b.before === undefined],
  ['hidden paragraph', 'hidden paragraphs', (b: Block) => !!b.hidden],
  ['suggestion', 'suggestions', (b: Block) => b.before !== undefined],
] as const;
const say = (n: number, one: string, many: string) => `${n.toLocaleString()} ${n === 1 ? one : many}`;
const flat = (text: string) => text.replace(/\s+/g, ' ').trim();
function tally(blocks: readonly Block[]) {
  const found = new Map<string, number>();
  for (const b of blocks) {
    const text = flat(b.text);
    if (text && !b.contents) found.set(text, (found.get(text) ?? 0) + 1);
  }
  return found;
}
/** The words of `all` that `other` does not have as often. */
function missing(all: readonly Block[], other: readonly Block[]) {
  const there = tally(other);
  return all.flatMap((b) => {
    const text = flat(b.text),
      n = there.get(text) ?? 0;
    if (!text || b.contents) return [];
    if (!n) return [text];
    there.set(text, n - 1);
    return [];
  });
}
const short = (text: string) => (text.length > 60 ? text.slice(0, 60).trimEnd() + '…' : text);
const details: Record<Exclude<keyof About, 'custom'>, string> = {
  title: 'Title',
  subject: 'Subject',
  author: 'Author',
  keywords: 'Keywords',
  category: 'Category',
  remarks: 'Remarks',
  changedBy: 'Last changed by',
  company: 'Company',
  manager: 'Manager',
};
const edgesOf = (r: Review) =>
  r.setup
    ? papersOf(r.blocks, r.setup).reduce(
        (n, p) => n + [p.headers, p.footers].reduce((m, e) => m + Object.values(e).filter(Boolean).length, 0),
        0,
      )
    : 0;
const notesOf = (r: Review) => r.blocks.filter((b) => b.comment).length + (r.notes?.length ?? 0);

/** What is in a copy that was read back from the disk. `sent` is what should be in it, and `original` the file it was
 * made from. */
export function copyReport(sent: readonly Block[], copy: Review, original?: Review): CopyReport {
  const kept: string[] = [],
    changed: string[] = [],
    left: string[] = [];
  // This is the check that matters: everything on screen has to be in the file.
  for (const text of missing(sent, copy.blocks)) left.push(`Not found in the copy: “${short(text)}”`);
  const count = (one: string, many: string, now: number, wanted: number, before: number) => {
    if (now) kept.push(say(now, one, many));
    if (now < wanted) left.push(`${say(wanted - now, one, many)} from the screen`);
    else if (now < before) left.push(`${say(before - now, one, many)} of the original`);
  };
  for (const [one, many, is] of kinds) {
    const of = (blocks: readonly Block[] = []) => blocks.filter(is).length;
    count(one, many, of(copy.blocks), of(sent), of(original?.blocks));
  }
  count('comment', 'comments', notesOf(copy), sent.filter((b) => b.comment).length, original ? notesOf(original) : 0);
  count('header or footer', 'headers and footers', edgesOf(copy), 0, original ? edgesOf(original) : 0);
  if (!original) return { kept, changed, left, note: NOTE };
  const fresh = missing(copy.blocks, original.blocks).length;
  if (fresh)
    changed.push(
      say(fresh, 'paragraph or table is new or reads differently', 'paragraphs or tables are new or read differently'),
    );
  const [was, now] = [original.about, copy.about];
  if (was && now) {
    for (const [key, name] of Object.entries(details) as [keyof typeof details, string][])
      if (was[key] !== now[key]) changed.push(now[key] ? `${name}: ${short(now[key])}` : `${name} removed`);
    if (was.custom > now.custom) changed.push(say(was.custom - now.custom, 'other detail removed', 'other details removed'));
  }
  if (sent[0]?.styling) changed.push('The looks of paragraph styles');
  if (sent[0]?.paper || sent[0]?.book) changed.push('Page setup, headers or footers');
  return { kept, changed, left, note: NOTE };
}
const NOTE =
  'The words, tables, pictures and pages were read back from the saved file. How it looks in Word or LibreOffice is not checked here.';
