import type { Appearance, Grid, Picture } from './layout';
export interface Paper {
  size: 'A4' | 'Letter' | 'Legal';
  landscape: boolean;
  margin: number;
  header: string;
  footer: string;
  numbers: boolean;
}
export interface Block {
  /** New-document settings live on block zero to share undo and preview snapshots. */
  paper?: Paper;
  text: string;
  locked: boolean;
  hidden?: boolean;
  heading?: number;
  format?: Appearance;
  table?: Grid;
  picture?: Picture;
  before?: string;
  date?: string;
  comment?: string;
  author?: string;
}
export interface Review {
  blocks: Block[];
  revision: string;
  comments: boolean;
  notes?: { author: string; index: number | null; date?: string; text: string }[];
}
export function edit(block: Block, text: string, suggest: boolean, author = 'Reviewer'): Block {
  const out = { ...block, text };
  if (block.locked || block.table || block.picture || block.text === text) return block;
  if (suggest && out.before === undefined) {
    out.before = block.text;
    out.author = author;
    out.date = new Date().toISOString();
  }
  if (out.before === text) return resolve(out, true);
  return out;
}
export function resolve(block: Block, accept: boolean): Block {
  const out = { ...block };
  if (!accept && out.before !== undefined) out.text = out.before;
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
