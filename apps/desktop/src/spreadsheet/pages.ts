import { windowDo } from '@/lib/bridge';
import { columnName } from '@/components/grid/grid';
import { homePaper, papers, type Page } from './aside';

/** One millimetre in the pixels of a page. */
const MM = 96 / 25.4;
export interface PrintCell {
  text: string;
  style?: Partial<Record<string, string | number | undefined>>;
}
export interface PrintData {
  /** The number that stands beside each row, in the order they are printed. */
  rows: { source: number; cells: PrintCell[] }[];
  /** The number of each column in the file and its width on the screen. */
  columns: { source: number; width: number }[];
  /** Positions in `rows` and `columns` that start every page. */
  titleRows: number[];
  titleColumns: number[];
  /** At most this many rows on a page. Zero is as many as fit. */
  most: number;
  file: string;
  sheet: string;
}
export interface Plan {
  /** Positions in the data for every page, the repeated ones first. */
  pages: { rows: number[]; columns: number[] }[];
  scale: number;
  heights: number[];
  /** A row or column that is larger than a page. Its end can't be printed. */
  cut: boolean;
}
export function paperOf(page: Page): [width: number, height: number] {
  const [, w, h] = papers[page.paper ?? homePaper()];
  return page.landscape ? [h, w] : [w, h];
}
/** Fills one page after the other. A break ends the page after its row. */
export function split(sizes: number[], room: number, titles: number[], ends: ReadonlySet<number>, most = 0): number[][] {
  const out: number[][] = [];
  const fixed = new Set(titles);
  const head = titles.reduce((sum, i) => sum + sizes[i]!, 0);
  const last = Math.max(-1, ...titles);
  let now: number[] = [],
    used = 0,
    began = 0;
  const close = () => {
    if (now.length) out.push(began > last ? [...titles, ...now] : now);
    now = [];
    used = 0;
  };
  for (const [i, size] of sizes.entries()) {
    const start = began > last && titles.length ? head : 0;
    const body = now.filter((n) => !fixed.has(n)).length;
    if (now.length && (start + used + size > room + 0.01 || (most && !fixed.has(i) && body >= most))) close();
    if (!now.length) began = i;
    now.push(i);
    used += size;
    if (ends.has(i)) close();
  }
  close();
  return out;
}
export const HEAD_ROW = 20,
  HEAD_COLUMN = 44;
/** Decides what stands on which page. */
export function plan(data: PrintData, page: Page, heights: number[]): Plan {
  const [paperWidth, paperHeight] = paperOf(page);
  const [top, right, bottom, left] = page.margins;
  const edge = page.headings ? [HEAD_COLUMN, HEAD_ROW] : [0, 0];
  const wide = Math.max(40, (paperWidth - left - right) * MM),
    high = Math.max(40, (paperHeight - top - bottom) * MM);
  const widths = data.columns.map((c) => c.width);
  const after = (list: number[], sources: number[]) => {
    const marks = new Set(list);
    return new Set(sources.flatMap((s, i) => (marks.has(s) ? [i] : [])));
  };
  const rowEnds = after(
      page.breaks,
      data.rows.map((r) => r.source),
    ),
    columnEnds = after(
      page.columnBreaks,
      data.columns.map((c) => c.source),
    );
  // A page that is fitted has no breaks of its own in that direction. Otherwise the text would only get smaller.
  const none = new Set<number>();
  const [fitAcross, fitDown] = page.fit ?? [0, 0];
  const at = (scale: number) => ({
    across: split(widths, wide / scale - edge[0]!, data.titleColumns, fitAcross ? none : columnEnds),
    down: split(heights, high / scale - edge[1]!, data.titleRows, fitDown ? none : rowEnds, data.most),
  });
  let scale = Math.min(4, Math.max(0.1, page.scale / 100));
  let cells = at(page.fit ? 1 : scale);
  if (page.fit) {
    // The chosen number of rows on a page can need more pages than the file asks for.
    const least = split(heights, Infinity, data.titleRows, none, data.most).length;
    const [x, y] = [fitAcross, fitDown && Math.max(fitDown, least)];
    scale = 1;
    while (scale > 0.1 && ((x && cells.across.length > x) || (y && cells.down.length > y))) {
      scale = Math.max(0.1, scale * 0.97);
      cells = at(scale);
    }
  }
  const pages: Plan['pages'] = [];
  if (page.across) for (const rows of cells.down) for (const columns of cells.across) pages.push({ rows, columns });
  else for (const columns of cells.across) for (const rows of cells.down) pages.push({ rows, columns });
  // The repeated rows and columns take their part of every later page.
  const over = (sizes: number[], titles: number[], room: number) => {
    const head = titles.reduce((sum, i) => sum + sizes[i]!, 0),
      last = Math.max(-1, ...titles);
    return sizes.some((size, i) => size + (i > last ? head : 0) > room + 0.5);
  };
  const cut = over(widths, data.titleColumns, wide / scale - edge[0]!) || over(heights, data.titleRows, high / scale - edge[1]!);
  return { pages, scale, heights, cut };
}
export function words(text: string, at: { page: number; pages: number; sheet: string; file: string; now?: Date }) {
  const now = at.now ?? new Date();
  const values: Record<string, string> = {
    page: String(at.page),
    pages: String(at.pages),
    sheet: at.sheet,
    file: at.file,
    date: now.toLocaleDateString(),
    time: now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }),
  };
  return text.replace(/\{(page|pages|sheet|file|date|time)\}/g, (_, name: string) => values[name]!);
}
function table(data: PrintData, page: Page, columns: number[], rows: number[], heights?: number[]) {
  const grid = document.createElement('table');
  if (page.grid) grid.className = 'lines';
  const sizes = grid.appendChild(document.createElement('colgroup'));
  const column = (px: number) => (sizes.appendChild(document.createElement('col')).style.width = px + 'px');
  let total = page.headings ? HEAD_COLUMN : 0;
  if (page.headings) column(HEAD_COLUMN);
  for (const c of columns) {
    column(data.columns[c]!.width);
    total += data.columns[c]!.width;
  }
  grid.style.width = total + 'px';
  if (page.headings) {
    const line = grid.insertRow();
    line.style.height = HEAD_ROW + 'px';
    line.className = 'names';
    line.insertCell();
    for (const c of columns) line.insertCell().textContent = columnName(data.columns[c]!.source);
  }
  for (const r of rows) {
    const row = data.rows[r]!;
    const line = grid.insertRow();
    if (heights) line.style.height = heights[r] + 'px';
    if (page.headings) {
      const name = line.insertCell();
      name.className = 'name';
      name.textContent = String(row.source);
    }
    for (const c of columns) {
      const cell = line.insertCell(),
        { text, style } = row.cells[c]!;
      cell.textContent = text;
      if (style) Object.assign(cell.style, style);
    }
  }
  return grid;
}
/** One page of paper in its real size. */
export function sheetPage(data: PrintData, page: Page, plan: Plan, index: number, now?: Date): HTMLElement {
  const [width, height] = paperOf(page);
  const [top, right, bottom, left] = page.margins;
  const { rows, columns } = plan.pages[index]!;
  const paper = document.createElement('section');
  paper.className = 'sheet-page';
  Object.assign(paper.style, { width: width + 'mm', height: height + 'mm' });
  const area = paper.appendChild(document.createElement('div'));
  area.className = 'body';
  Object.assign(area.style, {
    top: top + 'mm',
    left: left + 'mm',
    width: width - left - right + 'mm',
    height: height - top - bottom + 'mm',
    justifyContent: page.centre[0] ? 'center' : 'start',
    alignItems: page.centre[1] ? 'center' : 'start',
  });
  // The box has the size on paper, so that the middle of the page can be found.
  const box = area.appendChild(document.createElement('div'));
  const edge = page.headings ? [HEAD_COLUMN, HEAD_ROW] : [0, 0];
  const sum = (list: number[], size: (i: number) => number) => list.reduce((n, i) => n + size(i), 0);
  box.style.width = (sum(columns, (c) => data.columns[c]!.width) + edge[0]!) * plan.scale + 'px';
  box.style.height = (sum(rows, (r) => plan.heights[r]!) + edge[1]!) * plan.scale + 'px';
  const grid = box.appendChild(table(data, page, columns, rows, plan.heights));
  if (plan.scale !== 1) Object.assign(grid.style, { transform: `scale(${plan.scale})`, transformOrigin: '0 0' });
  const at = {
    page: (page.first ?? 1) + index,
    pages: plan.pages.length,
    sheet: data.sheet,
    file: data.file,
    ...(now ? { now } : {}),
  };
  for (const [name, texts] of [
    ['header', page.header],
    ['footer', page.footer],
  ] as const) {
    if (!texts?.some(Boolean)) continue;
    const line = paper.appendChild(document.createElement(name));
    Object.assign(line.style, { left: left + 'mm', right: right + 'mm' });
    for (const text of texts) line.appendChild(document.createElement('span')).textContent = words(text, at);
  }
  return paper;
}
/** How high each row is when long texts are wrapped. Without a layout, as in a test, rows have one line. */
export function measure(data: PrintData, page: Page): number[] {
  const host = document.createElement('div');
  host.className = 'sheet-page measuring';
  host.setAttribute('aria-hidden', 'true');
  const all = data.columns.map((_, i) => i);
  const plain = { ...page, headings: false };
  const grid = host.appendChild(
    table(
      data,
      plain,
      all,
      data.rows.map((_, i) => i),
    ),
  );
  document.body.append(host);
  try {
    return [...grid.rows].map((r) => r.getBoundingClientRect().height || HEAD_ROW);
  } finally {
    host.remove();
  }
}
/** Shows the dialog of the system for all pages. */
export async function printSheet(data: PrintData, page: Page, plan: Plan) {
  if (document.getElementById('sheets')) throw new Error('Another document is being prepared.');
  if (plan.pages.length > 1000) throw new Error('Choose fewer cells. Up to 1,000 pages can be printed at once.');
  const host = document.createElement('div'),
    paper = document.createElement('style');
  const now = new Date();
  host.id = 'sheets';
  const [w, h] = paperOf(page);
  paper.textContent = `@page { size: ${w}mm ${h}mm; margin: 0 }`;
  host.append(paper, ...plan.pages.map((_, i) => sheetPage(data, page, plan, i, now)));
  let timer: ReturnType<typeof setTimeout>;
  function done() {
    clearTimeout(timer);
    host.remove();
    window.removeEventListener('afterprint', done);
  }
  document.body.append(host);
  window.addEventListener('afterprint', done);
  try {
    await windowDo('print');
    if (host.isConnected) timer = setTimeout(done, 60000);
  } catch (e) {
    done();
    throw e;
  }
}
