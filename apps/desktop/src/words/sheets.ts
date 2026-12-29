import { edgeOf, papersOf } from './paper';
import { kindsOf } from './edges';
import type { Block, Book, EdgeKind, Paper } from './review';

/** The room between two pages on screen, in pixels. */
export const GAP = 32;
/** Pixels of the page at 100 percent. */
export const px = (twips: number) => twips / 15;

/** Text that runs over pages of one size: a section, with the ones that go on without a new page. */
export interface Flow {
  first: number;
  /** The block after the last one. */
  end: number;
  /** Counted from zero. */
  section: number;
}
export interface Page {
  /** Among all pages of the document, counted from zero. */
  at: number;
  flow: number;
  /** In its flow, counted from zero. */
  n: number;
  section: number;
  /** What the page says about itself. */
  number: number;
  kind: EdgeKind;
}
export const goesOn = (p?: Paper) => p?.start === 'continuous';
export function flowsOf(blocks: readonly Block[], setup: Paper): Flow[] {
  const papers = papersOf(blocks, setup),
    flows: Flow[] = [{ first: 0, end: blocks.length, section: 0 }];
  let section = 0;
  blocks.forEach((b, i) => {
    if (!b.ends) return;
    section++;
    if (goesOn(papers[section]) || i + 1 >= blocks.length) return;
    flows.at(-1)!.end = i + 1;
    flows.push({ first: i + 1, end: blocks.length, section });
  });
  return flows;
}
/** Every page with its number and the kind of its header. `starts` are the first blocks of the pages of each flow. */
export function pagesIn(
  blocks: readonly Block[],
  papers: readonly Paper[],
  book: Book,
  flows: readonly Flow[],
  starts: readonly number[][],
): Page[] {
  const pages: Page[] = [];
  let number = 0,
    before = -1;
  flows.forEach((flow, f) => {
    const own = starts[f]?.length ? starts[f]! : [0];
    let cursor = flow.first,
      section = flow.section;
    own.forEach((start, n) => {
      // Layout is measured after rendering. Earlier page starts can point beyond a deleted section until then.
      const at = flow.first + start;
      if (n && at >= flow.end) return;
      while (cursor < at) if (blocks[cursor++]!.ends) section++;
      const paper = papers[section]!,
        begins = section !== before;
      number++;
      if (begins && paper.numberFrom !== undefined) number = paper.numberFrom;
      else if (begins && !n && ((paper.start === 'evenPage' && number % 2) || (paper.start === 'oddPage' && !(number % 2))))
        number++;
      before = section;
      const kinds = kindsOf(paper, book);
      const kind = begins && kinds.includes('first') ? 'first' : kinds.includes('even') && !(number % 2) ? 'even' : 'usual';
      pages.push({ at: pages.length, flow: f, n, section, number, kind });
    });
  });
  return pages;
}
/** Where the text of a page begins and how much room there is for it. A long header or footer pushes it, unless the margin
 * was set to stay. */
export function roomOf(paper: Paper, header: number, footer: number) {
  const side = (margin: number, edge: number, own: number) =>
    margin < 0 ? px(-margin) : Math.max(px(margin), own && px(edge) + own);
  const top = side(paper.top, paper.head, header),
    bottom = side(paper.bottom, paper.foot, footer);
  return { top, bottom, height: Math.max(40, px(paper.height) - top - bottom) };
}
export const edgeFor = (papers: readonly Paper[], page: Pick<Page, 'section' | 'kind'>, part: 'headers' | 'footers') =>
  edgeOf(papers, page.section, part, page.kind);
