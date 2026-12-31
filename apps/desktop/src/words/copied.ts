import type { CopyReport } from '@/components/SavedCopy.vue';
import { papersOf } from './paper';
import type { About, Block, Edge, Paper, Review } from './review';
import type { Piece } from './runs';
import type { Picture } from './layout';

/** A picture that is too large to be shown is in the file like any other one. */
type Part = Block & { unseen?: boolean };
const partsOf = (r: Review | undefined): Part[] =>
  (r?.blocks ?? []).map((b, i) => (r!.styles?.blocks?.[i]?.unseen ? { ...b, unseen: true } : b));
const kinds = [
  ['paragraph', 'paragraphs', (b: Part) => !b.table && !b.picture && !b.contents && !!b.text.trim()],
  ['table', 'tables', (b: Part) => !!b.table],
  ['picture', 'pictures', (b: Part) => !!b.picture || !!b.unseen],
  ['contents list', 'contents lists', (b: Part) => !!b.contents],
  ['protected part', 'protected parts', (b: Part) => b.locked && !b.table && !b.unseen && b.before === undefined],
  ['hidden paragraph', 'hidden paragraphs', (b: Part) => !!b.hidden],
  ['suggestion', 'suggestions', (b: Part) => b.before !== undefined],
] as const;
const say = (n: number, one: string, many: string) => `${n.toLocaleString()} ${n === 1 ? one : many}`;
const flat = (text: string) => text.replace(/\s+/g, ' ').trim();
/** What `all` has more often than `other`. Empty words do not count. */
function gone(all: readonly string[], other: readonly string[]) {
  const there = new Map<string, number>();
  for (const text of other) there.set(text, (there.get(text) ?? 0) + 1);
  return all.filter((text) => {
    const n = there.get(text) ?? 0;
    if (n) there.set(text, n - 1);
    return !!text && !n;
  });
}
const texts = (blocks: readonly Block[]) => blocks.flatMap((b) => (b.contents ? [] : [flat(b.text)]));
/** A paragraph with a comment or a suggestion is only read as words again, so its links and notes are not known. */
const known = (b: Block) => !b.locked && b.before === undefined && !b.comment;
const notes = (blocks: readonly Block[], kind: 'footnote' | 'endnote') =>
  blocks.flatMap((b) => (b.runs ?? []).flatMap((p) => (p[kind] ? [flat(p[kind])] : [])));
/** Where each link goes. The words of one link can be in several pieces. */
const links = (blocks: readonly Block[]) =>
  blocks.flatMap((b) => (b.runs ?? []).flatMap((p, i, all) => (p.link && p.link !== all[i - 1]?.link ? [p.link] : [])));
/** A picture that was added here comes back as a part that is kept as it is. */
function said(p: Piece) {
  if (p.picture || (p.field === 'kept' && p.text === 'Picture')) return '{picture}';
  return p.field && p.field !== 'kept' ? '{' + p.field + '}' : p.text;
}
function edgeWords(e: Edge) {
  const words = (pieces: Piece[]) => pieces.map(said).join('');
  const own = e.kept ? (e.shown ?? '') : e.lines.map((l) => [l.left, l.middle, l.right].map(words).join(' ')).join(' ');
  return flat(own + ' ' + (e.watermark ?? ''));
}
const headers = (papers: readonly Paper[], even: boolean) =>
  papers.flatMap((p) =>
    [p.headers, p.footers].flatMap((all) =>
      [all.usual, p.firstPage ? all.first : undefined, even ? all.even : undefined].flatMap((e) => (e ? [edgeWords(e)] : [])),
    ),
  );
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
/** Without a side, a picture beside the words stands on the left. */
const place = (p: Picture) => [flat(p.description), p.wrap, p.align ?? (p.wrap ? 'left' : undefined), p.vertical];
const placed = (a: Picture, b: Picture) => Math.abs(a.width - b.width) <= 1 && same(place(a), place(b));
/** How the words of a paragraph look and what hangs on them, without their places in the file. */
const dress = (b: Block) => [
  b.heading,
  b.list && [b.list.kind, b.list.level],
  b.format,
  b.runs?.map((p) => [p.text, p.format, p.link, p.footnote, p.endnote]),
];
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
  const absent = (what: string, all: readonly string[], other: readonly string[]) => {
    for (const text of gone(all, other)) left.push(`Not found in the copy: ${what}“${short(text)}”`);
  };
  const [wanted, found] = [texts(sent), texts(copy.blocks)];
  absent('', wanted, found);
  if (!left.length && wanted.length === found.length && !same(wanted, found))
    left.push('The order on the screen. The paragraphs of the copy stand in another one.');
  const plain = sent.filter(known);
  absent('the footnote ', notes(plain, 'footnote'), notes(copy.blocks, 'footnote'));
  absent('the endnote ', notes(plain, 'endnote'), notes(copy.blocks, 'endnote'));
  absent('the link to ', links(plain), links(copy.blocks));
  const fresh = sent.flatMap((b) => (b.comment ? [flat(b.comment)] : []));
  absent(
    'the comment ',
    fresh,
    (copy.notes ?? []).map((n) => flat(n.text)),
  );
  const setup = sent[0]?.paper ?? original?.setup;
  const pages = [...sent.flatMap((b) => (b.ends ? [b.ends] : [])), ...(setup ? [setup] : [])];
  const there = new Set(copy.setup ? headers(papersOf(copy.blocks, copy.setup), true) : []);
  const even = (sent[0]?.book ?? original?.book)?.evenPages ?? false;
  for (const text of new Set(headers(pages, even)))
    if (text && !there.has(text)) left.push(`Not found in the copy: the header or footer “${short(text)}”`);
  const aligned = sent.length === copy.blocks.length;
  const pairs = aligned ? sent.map((b, i) => [b, copy.blocks[i]!] as const) : [];
  const moved = pairs.filter(([a, b]) => a.picture && b.picture && !placed(a.picture, b.picture)).length;
  if (moved)
    left.push(
      say(moved, 'picture has another size, place or description', 'pictures have another size, place or description') +
        ' than on the screen',
    );
  const count = (one: string, many: string, now: number, wanted: number, before: number) => {
    if (now) kept.push(say(now, one, many));
    if (now < wanted) left.push(`${say(wanted - now, one, many)} from the screen`);
    else if (now < before) left.push(`${say(before - now, one, many)} of the original`);
  };
  const [back, before] = [partsOf(copy), partsOf(original)];
  const shown = sent.map((b): Part => (b.locked && before[b.source ?? -1]?.unseen ? { ...b, unseen: true } : b));
  for (const [one, many, is] of kinds) {
    const of = (blocks: readonly Part[]) => blocks.filter(is).length;
    count(one, many, of(back), of(shown), of(before));
  }
  count('comment', 'comments', notesOf(copy), fresh.length, original ? notesOf(original) + fresh.length : 0);
  count('header or footer', 'headers and footers', edgesOf(copy), 0, original ? edgesOf(original) : 0);
  if (!original) return { kept, changed: ['This is a new document, so there is no original to compare with.'], left, note: NOTE };
  const other = gone(found, texts(original.blocks)).length;
  if (other)
    changed.push(
      say(other, 'paragraph or table is new or reads differently', 'paragraphs or tables are new or read differently'),
    );
  const sources = sent.flatMap((b) => (b.source === undefined ? [] : [b.source]));
  if (sources.some((n, i) => i && n < sources[i - 1]!)) changed.push('The order of the paragraphs');
  const old = (b: Block) => (b.source === undefined ? undefined : original.blocks[b.source]);
  const twins = pairs.flatMap(([a, b]) => {
    const from = old(a);
    return from && flat(from.text) === flat(b.text) ? [[from, b] as const] : [];
  });
  const dressed = twins.filter(([a, b]) => !a.locked && !b.locked && !a.table && !b.table && !same(dress(a), dress(b))).length;
  if (dressed)
    changed.push(
      say(
        dressed,
        'paragraph has the same words with other formatting, links or notes',
        'paragraphs have the same words with other formatting, links or notes',
      ),
    );
  const turned = twins.filter(([a, b]) => a.picture && b.picture && !placed(a.picture, b.picture)).length;
  if (turned)
    changed.push(
      say(turned, 'picture has another size, place or description', 'pictures have another size, place or description'),
    );
  const [was, now] = [original.about, copy.about];
  if (was && now) {
    for (const [key, name] of Object.entries(details) as [keyof typeof details, string][])
      if (was[key] !== now[key]) changed.push(now[key] ? `${name}: ${short(now[key])}` : `${name} removed`);
    if (was.custom > now.custom) changed.push(say(was.custom - now.custom, 'other detail removed', 'other details removed'));
  }
  if (sent[0]?.styling) changed.push('The looks of paragraph styles');
  if (sent[0]?.paper || sent[0]?.book || sent.some((b) => !same(b.ends, old(b)?.ends)))
    changed.push('Page setup, headers or footers');
  return { kept, changed, left, note: NOTE };
}
const NOTE =
  'Read back and compared: the words and their order, headers and footers, comments, footnotes, links, and the size and place of pictures. Not checked: fonts, colours, the design of tables, where pages end, and how the copy looks in Word or LibreOffice.';
