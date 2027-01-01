import { createApp } from 'vue';
import FigureDrawing from './FigureDrawing.vue';
import type { Look, Shown } from './figure';

/** A chart on the paper, by the places of its first row and column in the data. */
export interface PrintChart {
  /** Names it among all charts of the file. */
  key: string;
  name: string;
  row: number;
  column: number;
  x: number;
  y: number;
  width: number;
  height: number;
  look: Look;
  data: Shown;
}
/** The colours of the light screen, because paper is white whatever the screen is. */
const light: Record<string, string> = {
  '--ink': '#000',
  '--muted': '#444',
  '--panel': '#fff',
  '--line': '#ddd',
  '--line-strong': '#888',
  '--figure-1': '#257de0',
  '--figure-2': '#f47230',
  '--figure-3': '#00b894',
  '--figure-4': '#f2a600',
  '--figure-5': '#ee7fac',
  '--figure-6': '#008a17',
  '--figure-7': '#6a4ce2',
  '--figure-8': '#ec4647',
};
let count = 0;
/** The chart as the sheet draws it. Each drawing has names of its own, or the patterns of one would colour another. */
function drawing({ look, data, width, height }: PrintChart): HTMLElement {
  const host = document.createElement('div');
  const app = createApp(FigureDrawing, { look, data, width, height, style: light });
  app.config.idPrefix = `print${++count}`;
  app.mount(host);
  const still = host.firstElementChild!.cloneNode(true) as HTMLElement;
  app.unmount();
  return still;
}
/** Where a line of the sheet stands on a page that starts with repeated ones. */
export interface Along {
  /** The room of the repeated lines, and of the others. */
  lead: number;
  room: number;
  /** How far a line is from the first one that is not repeated. It can be on the page before. */
  to: (line: number) => number;
}
export function along(lines: number[], sizes: number[]): Along {
  const gap = lines.findIndex((n, i) => i > 0 && n !== lines[i - 1]! + 1);
  const own = gap < 0 ? lines : lines.slice(gap);
  const sum = (from: number, to: number) => sizes.slice(from, to).reduce((n, size) => n + size, 0);
  const first = own[0] ?? 0;
  return {
    lead: gap < 0 ? 0 : lines.slice(0, gap).reduce((n, i) => n + sizes[i]!, 0),
    room: own.reduce((n, i) => n + sizes[i]!, 0),
    to: (line) => (line < first ? -sum(line, first) : sum(first, line)),
  };
}
const stands = (chart: PrintChart, down: Along, across: Along) => {
  const [left, top] = [across.to(chart.column) + chart.x, down.to(chart.row) + chart.y];
  const on = left < across.room && top < down.room && left + chart.width > 0 && top + chart.height > 0;
  return on ? { chart, left, top } : undefined;
};
/** The charts that end on another page than they begin, because they do not fit or a break goes through them. */
export function divided(
  charts: readonly PrintChart[],
  pages: { rows: number[]; columns: number[] }[],
  heights: number[],
  widths: number[],
) {
  if (!charts.length) return [];
  const places = pages.map((p) => [along(p.rows, heights), along(p.columns, widths)] as const);
  return charts.filter((chart) => places.filter(([down, across]) => stands(chart, down, across)).length > 1);
}
/** The charts over the cells of one page. A chart that is larger than a page goes on with the next one. */
export function chartLayer(charts: readonly PrintChart[], down: Along, across: Along, edge: readonly [number, number]) {
  const shown = charts.flatMap((chart) => stands(chart, down, across) ?? []);
  if (!shown.length) return;
  const layer = document.createElement('div');
  layer.className = 'floats';
  Object.assign(layer.style, {
    left: edge[0] + across.lead + 'px',
    top: edge[1] + down.lead + 'px',
    width: across.room + 'px',
    height: down.room + 'px',
  });
  for (const { chart, left, top } of shown) {
    const box = layer.appendChild(document.createElement('div'));
    Object.assign(box.style, { left: left + 'px', top: top + 'px', width: chart.width + 'px', height: chart.height + 'px' });
    box.append(drawing(chart));
  }
  return layer;
}
