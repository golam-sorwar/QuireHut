import { paragraph } from './layout';
import { spliceText } from './runs';
import type { Block } from './review';

export type CaptionKind = 'Figure' | 'Table';

/** The kind of caption a paragraph starts with, as in “Figure 2: River”. */
export function captionKind(text: string): CaptionKind | undefined {
  const match = /^\s*(figure|table)\s*\d+\s*(?:[:：–—-]|\.\s*\S)/i.exec(text);
  return match ? (match[1]!.toLowerCase() === 'figure' ? 'Figure' : 'Table') : undefined;
}

export interface Recount {
  blocks: Block[];
  /** How many caption and source numbers were written again. */
  captions: number;
  sources: number;
}

export const recounted =
  'Caption and source numbers were counted again. Figures, tables and citations named in the text keep the number they show.';

/** Captions and sources are plain text. After paragraphs change place or go away, their numbers count from the front
 * again, in one step together with the move. A paragraph with a pending suggestion keeps its words until it is decided. */
export function recount(blocks: Block[]): Recount {
  const next = blocks.slice();
  let captions = 0;
  const count: Record<CaptionKind, number> = { Figure: 0, Table: 0 };
  next.forEach((b, i) => {
    if (b.hidden || !paragraph(b)) return;
    const kind = captionKind(b.text);
    if (!kind) return;
    const want = ++count[kind];
    if (b.before !== undefined) return;
    const digits = /^(\s*(?:figure|table)\s*)(\d+)(?=\s*(?:[:：–—-]|\.\s*\S))/i.exec(b.text);
    if (!digits || Number(digits[2]) === want) return;
    const at = digits[1]!.length;
    next[i] = spliceText(b, at, at + digits[2]!.length, String(want));
    captions++;
  });
  let sources = 0;
  const mark = next.findIndex((b) => !b.hidden && b.heading && b.text === 'References');
  // Only a clean list of entries, where every line names its own number, counts again.
  if (
    mark >= 0 &&
    !next
      .slice(mark + 1)
      .some((b) => b.hidden || !paragraph(b) || b.heading || b.before !== undefined || !/^\[\d+\] /.test(b.text))
  ) {
    next.forEach((b, i) => {
      if (i <= mark) return;
      const digits = /^\[(\d+)\] /.exec(b.text);
      const want = i - mark;
      if (!digits || Number(digits[1]) === want) return;
      next[i] = spliceText(b, 1, 1 + digits[1]!.length, String(want));
      sources++;
    });
  }
  return { blocks: next, captions, sources };
}
