import { windowDo } from '@/lib/bridge';
import { columnName } from '@/components/grid/grid';
import { homePaper, papers, plainPage, type Page } from './aside';
import type { LeftOut } from './leftOut';
import { along, chartLayer, divided, type PrintChart } from './printCharts';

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
  /** The comments of these cells. */
  remarks?: { at: string; text: string }[];
  charts?: PrintChart[];
  /** What lies on these cells and is not printed. */
  left?: LeftOut;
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
/** The lines under each chart, from the first to the last. Such lines stay on one page when they fit. */
function covered(charts: readonly PrintChart[] | undefined, sizes: number[], rows: boolean): Map<number, number> {
  const out = new Map<number, number>();
  for (const chart of charts ?? []) {
    const first = rows ? chart.row : chart.column;
    let left = rows ? chart.y + chart.height : chart.x + chart.width,
      last = first;
    while ((left -= sizes[last] ?? Infinity) > 0.5) last++;
    out.set(first, Math.max(out.get(first) ?? 0, last));
  }
  return out;
}
/** Fills one page after the other. A break ends the page after its row. */
export function split(
  sizes: number[],
  room: number,
  titles: number[],
  ends: ReadonlySet<number>,
  most = 0,
  whole: ReadonlyMap<number, number> = new Map(),
): number[][] {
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
    // A chart that would be cut in two starts a new page, if it fits there.
    const until = whole.get(i);
    const block = until === undefined ? 0 : sizes.slice(i, until + 1).reduce((sum, n) => sum + n, 0);
    const moves = body > 0 && start + used + block > room + 0.01 && (i > last ? head : 0) + block <= room;
    if (now.length && (start + used + size > room + 0.01 || (most && !fixed.has(i) && body >= most) || moves)) close();
    if (!now.length) began = i;
    now.push(i);
    used += size;
    if (ends.has(i)) close();
  }
  close();
  return out;
}
export const HEAD_ROW = 21,
  HEAD_COLUMN = 44;
/** The rows and columns after which the breaks of the page stand, by their places in the data. */
export function endsOf(data: PrintData, page: Page) {
  const after = (breaks: number[], titles: number[], items: { source: number }[]) => {
    const rising = items.every((item, i) => !i || item.source > items[i - 1]!.source);
    const ends = new Map(items.map((item, i) => [item.source, i]));
    return new Set(
      breaks.flatMap((mark) => {
        // The row itself can be hidden. Then the page ends with the one before it.
        const at = ends.get(mark) ?? (rising ? items.findLastIndex((item) => item.source < mark) : -1);
        // A heading that is only repeated here does not get a page of its own.
        const alone = titles.includes(at) && items[at + 1] && items[at + 1]!.source > mark + 1;
        return at < 0 || at === items.length - 1 || alone ? [] : [at];
      }),
    );
  };
  return {
    rows: after(page.breaks, data.titleRows, data.rows),
    columns: after(page.columnBreaks, data.titleColumns, data.columns),
  };
}
/** Decides what stands on which page. */
export function plan(data: PrintData, page: Page, heights: number[]): Plan {
  const [paperWidth, paperHeight] = paperOf(page);
  const [top, right, bottom, left] = page.margins;
  const edge = page.headings ? [HEAD_COLUMN, HEAD_ROW] : [0, 0];
  const wide = Math.max(40, (paperWidth - left - right) * MM),
    high = Math.max(40, (paperHeight - top - bottom) * MM);
  const widths = data.columns.map((c) => c.width);
  const { rows: rowEnds, columns: columnEnds } = endsOf(data, page);
  // A page that is fitted has no breaks of its own in that direction. Otherwise the text would only get smaller.
  const none = new Set<number>();
  const [wholeColumns, wholeRows] = [covered(data.charts, widths, false), covered(data.charts, heights, true)];
  const [fitAcross, fitDown] = page.fit ?? [0, 0];
  const at = (scale: number) => ({
    across: split(widths, wide / scale - edge[0]!, data.titleColumns, fitAcross ? none : columnEnds, 0, wholeColumns),
    down: split(heights, high / scale - edge[1]!, data.titleRows, fitDown ? none : rowEnds, data.most, wholeRows),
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
export function table(data: PrintData, page: Page, columns: number[], rows: number[], heights?: number[]) {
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
/** A sheet, or the list of its comments, with its pages. */
export interface Part {
  data: PrintData;
  page: Page;
  plan: Plan;
  /** It goes on with the sheet before it. */
  goesOn?: boolean;
}
/** Where a page stands among all that are printed. */
export interface Spot {
  number: number;
  total: number;
  /** The first page of its sheet. */
  start: boolean;
  now?: Date;
}
export function pagesOf(parts: Part[]): { part: Part; index: number; spot: Spot }[] {
  const total = parts.reduce((n, p) => n + p.plan.pages.length, 0);
  let number = 0;
  return parts.flatMap((part) => {
    if (part.page.first !== null && !part.goesOn) number = part.page.first - 1;
    return part.plan.pages.map((_, index) => ({ part, index, spot: { number: ++number, total, start: !index && !part.goesOn } }));
  });
}
/** The comments as a list that is printed after the cells. */
export function remarkPart(data: PrintData, from: Page): Part | undefined {
  if (from.notes !== 'end' || !data.remarks?.length) return;
  const page: Page = {
    ...from,
    grid: false,
    headings: false,
    breaks: [],
    columnBreaks: [],
    fit: null,
    scale: 100,
    across: false,
  };
  const wide = (paperOf(page)[0] - page.margins[1] - page.margins[3]) * MM;
  const list: PrintData = {
    ...data,
    remarks: [],
    charts: [],
    most: 0,
    titleRows: [],
    titleColumns: [],
    columns: [72, Math.max(80, Math.floor(wide) - 72)].map((width, i) => ({ source: i + 1, width })),
    rows: data.remarks.map(({ at, text }, i) => ({
      source: i + 1,
      cells: [at, text].map((t) => ({
        text: t,
        style: { textAlign: 'left', verticalAlign: 'top', fontWeight: t === at ? '600' : '' },
      })),
    })),
  };
  return { data: list, page, plan: plan(list, page, measure(list, page)), goesOn: true };
}
/** A chart on a page of its own, as large as the page allows. */
export function chartPart(data: PrintData, from: Page, chart: PrintChart): Part {
  const [w, h] = paperOf(from),
    [top, right, bottom, left] = from.margins;
  const room = Math.min(((w - left - right) * MM) / chart.width, ((h - top - bottom) * MM) / chart.height);
  const page: Page = {
    ...from,
    grid: false,
    headings: false,
    breaks: [],
    columnBreaks: [],
    fit: null,
    scale: Math.max(10, Math.min(400, Math.floor(room * 100))),
  };
  const only: PrintData = {
    ...data,
    remarks: [],
    most: 0,
    titleRows: [],
    titleColumns: [],
    columns: [{ source: 1, width: chart.width }],
    rows: [{ source: 1, cells: [{ text: '' }] }],
    charts: [{ ...chart, row: 0, column: 0, x: 0, y: 0 }],
  };
  return { data: only, page, plan: plan(only, page, [chart.height]), goesOn: true };
}
/** The charts of these pages that are cut in parts. */
export const dividedIn = ({ data, plan }: Part) =>
  divided(
    data.charts ?? [],
    plan.pages,
    plan.heights,
    data.columns.map((c) => c.width),
  );
/** The page to start with. Columns go on one page when the file asks for nothing else and the text stays readable. */
export function startingPage(data: PrintData, saved: Page | null | undefined, heights: number[]): Page {
  if (saved) return saved;
  const page = plainPage();
  if (new Set(plan(data, page, heights).pages.map((p) => p.columns[0])).size < 2) return page;
  const fitted: Page = { ...page, fit: [1, 0] };
  return plan(data, fitted, heights).scale < 0.5 ? page : fitted;
}
/** The texts above and below a page. */
export function textsOf(page: Page, { number, start }: Spot) {
  if (page.own[0] && start) return { header: page.firstHeader, footer: page.firstFooter };
  if (page.own[1] && number % 2 === 0) return { header: page.evenHeader, footer: page.evenFooter };
  return { header: page.header, footer: page.footer };
}
/** One page of paper in its real size. */
export function sheetPage({ data, page, plan }: Part, index: number, spot: Spot): HTMLElement {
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
  box.appendChild(table(data, page, columns, rows, plan.heights));
  const charts = chartLayer(
    data.charts ?? [],
    along(rows, plan.heights),
    along(
      columns,
      data.columns.map((c) => c.width),
    ),
    [edge[0]!, edge[1]!],
  );
  if (charts) {
    const over = box.appendChild(document.createElement('div'));
    over.className = 'over';
    over.append(charts);
  }
  if (plan.scale !== 1)
    for (const part of box.children)
      Object.assign((part as HTMLElement).style, { transform: `scale(${plan.scale})`, transformOrigin: '0 0' });
  const at = {
    page: spot.number,
    pages: spot.total,
    sheet: data.sheet,
    file: data.file,
    ...(spot.now ? { now: spot.now } : {}),
  };
  for (const [name, texts] of Object.entries(textsOf(page, spot))) {
    if (!texts?.some(Boolean)) continue;
    const line = paper.appendChild(document.createElement(name));
    Object.assign(line.style, { left: left + 'mm', right: right + 'mm' });
    for (const text of texts) line.appendChild(document.createElement('span')).textContent = words(text, at);
  }
  return paper;
}
/** How high each row is when long texts are wrapped. Lines between the cells take room, so they are always counted.
 * Without a layout, as in a test, rows have one line. */
export function measure(data: PrintData, page: Page): number[] {
  const host = document.createElement('div');
  host.className = 'sheet-page measuring';
  host.setAttribute('aria-hidden', 'true');
  const all = data.columns.map((_, i) => i);
  const plain = { ...page, headings: false, grid: true };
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
/** A page on the paper of the first one. A page in the other direction is turned, as a printer does it. */
function onPaper(page: HTMLElement, own: [number, number], paper: [number, number]) {
  if (own[0] === paper[0] && own[1] === paper[1]) return page;
  const turned = own[0] > own[1] !== paper[0] > paper[1];
  const [w, h] = turned ? [own[1], own[0]] : own;
  const scale = Math.min(1, paper[0] / w, paper[1] / h);
  const sheet = document.createElement('section');
  sheet.className = 'sheet-page';
  Object.assign(sheet.style, { width: paper[0] + 'mm', height: paper[1] + 'mm' });
  Object.assign(page.style, {
    position: 'absolute',
    transformOrigin: '0 0',
    transform: (turned ? `translateX(${w * scale}mm) ` : '') + `scale(${scale})` + (turned ? ' rotate(90deg)' : ''),
  });
  sheet.append(page);
  return sheet;
}
/** Shows the dialog of the system for all pages. */
export async function printSheet(parts: Part[]) {
  if (document.getElementById('sheets')) throw new Error('Another document is being prepared.');
  const pages = pagesOf(parts);
  if (pages.length > 1000) throw new Error('Choose fewer cells. Up to 1,000 pages can be printed at once.');
  const host = document.createElement('div'),
    paper = document.createElement('style');
  const now = new Date();
  host.id = 'sheets';
  const size = paperOf(parts[0]!.page),
    [w, h] = size;
  paper.textContent = `@page { size: ${w}mm ${h}mm; margin: 0 }`;
  host.append(
    paper,
    ...pages.map(({ part, index, spot }) => onPaper(sheetPage(part, index, { ...spot, now }), paperOf(part.page), size)),
  );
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
