import { measureTextWidth } from '@/components/grid/grid';

export const kinds = [
  ['Column', 'Columns'],
  ['Bar', 'Bars'],
  ['Stacked', 'Stacked columns'],
  ['Line', 'Line'],
  ['Area', 'Area'],
  ['Pie', 'Pie'],
  ['Scatter', 'Points'],
] as const;
export type Kind = (typeof kinds)[number][0];
/** What a chart shows. Rows and columns are those of the sheet, counted from 1. */
export interface Look {
  kind: Kind;
  title: string;
  firstRow: number;
  lastRow: number;
  firstColumn: number;
  lastColumn: number;
  across: boolean;
  names: boolean;
  labels: boolean;
  colours: string[];
  values: boolean;
  legend: boolean;
  trend: boolean;
  xTitle: string;
  yTitle: string;
  min: number | null;
  max: number | null;
}
export interface ChartPlace {
  row: number;
  column: number;
  x: number;
  y: number;
  width: number;
  height: number;
}
export interface Shown {
  labels: string[];
  /** The labels as numbers, for points. */
  places: (number | null)[];
  series: { name: string; values: (number | null)[] }[];
}
export interface SheetChart {
  id: number;
  /** Where its corner is among the rows and columns that are shown. */
  row: number;
  column: number;
  place: ChartPlace;
  look: Look | null;
  /** Made here, so everything about it can be changed. */
  own: boolean;
  title?: string;
  data?: Shown | null;
}
/** Told apart by people with every kind of colour vision, in this order. The dark screen has its own steps of them. */
export const colourful = ['#257de0', '#f47230', '#00b894', '#f2a600', '#ee7fac', '#008a17', '#6a4ce2', '#ec4647'];
export const tone = (look: Look, i: number) => {
  const own = look.colours[i % Math.max(1, look.colours.length)] ?? colourful[i % colourful.length]!;
  const at = colourful.indexOf(own.toLowerCase());
  return at < 0 ? own : `var(--figure-${at + 1})`;
};
/** How many colours the chart has room for: one for each series, or each slice. */
export const parts = (look: Look, data?: Shown | null) =>
  look.kind === 'Pie' ? Math.min(8, data?.series[0]?.values.length ?? 1) : (data?.series.length ?? 1);

const plain = new Intl.NumberFormat(undefined, { maximumFractionDigits: 6 });
const brief = new Intl.NumberFormat(undefined, { notation: 'compact', maximumFractionDigits: 2 });
export const number = (n: number) => plain.format(n);
const mark = (n: number, most: number) => (most >= 10_000 ? brief : plain).format(n);

/** Round steps that cover everything from the lowest to the highest value. */
export function ticks(low: number, high: number, room: number): number[] {
  if (!(high > low)) high = low + 1;
  const raw = (high - low) / Math.max(1, room);
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((n) => n * power).find((n) => n >= raw * 0.999)!;
  const from = Math.floor(low / step + 1e-9),
    to = Math.ceil(high / step - 1e-9);
  return Array.from({ length: Math.min(60, to - from + 1) }, (_, i) => Number(((from + i) * step).toPrecision(12)));
}
/** The straight line that is closest to the points. */
export function trend(points: { x: number; y: number }[]) {
  const n = points.length;
  if (n < 2) return;
  const mx = points.reduce((a, p) => a + p.x, 0) / n,
    my = points.reduce((a, p) => a + p.y, 0) / n;
  const spread = points.reduce((a, p) => a + (p.x - mx) ** 2, 0);
  if (!spread) return;
  const slope = points.reduce((a, p) => a + (p.x - mx) * (p.y - my), 0) / spread;
  return (x: number) => my + slope * (x - mx);
}
const size = 11;
const wide = (s: string) => measureTextWidth(s, size);
export function shorten(text: string, room: number) {
  if (wide(text) <= room) return text;
  const most = Math.max(1, Math.floor((text.length * room) / wide(text)) - 1);
  return text.slice(0, most).trimEnd() + '…';
}

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}
interface Bar extends Box {
  colour: string;
  /** The end that is round: away from the line where values start. */
  end: 'top' | 'bottom' | 'left' | 'right' | '';
}
interface Words {
  x: number;
  y: number;
  text: string;
  anchor: 'start' | 'middle' | 'end';
}
export interface Drawing {
  plot: Box;
  grid: { x1: number; y1: number; x2: number; y2: number; base: boolean }[];
  words: Words[];
  bars: Bar[];
  lines: { path: string; area?: string; colour: string }[];
  dots: { x: number; y: number; colour: string; tip: string }[];
  slices: { path: string; colour: string; tip: string }[];
  trends: string[];
  legend: { x: number; y: number; text: string; colour: string }[];
  /** The part of the picture that belongs to each label, for its values under the pointer. */
  bands: Box[];
  titles: { x?: number; y?: number; side?: number };
}
const at = (n: number) => Math.round(n * 10) / 10;

export function draw(look: Look, data: Shown, width: number, height: number): Drawing {
  const out: Drawing = {
    plot: { x: 0, y: 0, width: 0, height: 0 },
    grid: [],
    words: [],
    bars: [],
    lines: [],
    dots: [],
    slices: [],
    trends: [],
    legend: [],
    bands: [],
    titles: {},
  };
  const { kind } = look,
    pie = kind === 'Pie',
    flat = kind === 'Bar',
    series = data.series,
    count = Math.max(0, ...series.map((s) => s.values.length));
  const label = (i: number) => data.labels[i] || (look.labels ? '(Empty)' : String(i + 1));
  const nameOf = (i: number) => series[i]!.name || 'Series ' + (i + 1);
  let bottom = height - 10;
  if (look.legend) {
    const items = pie
      ? Array.from({ length: Math.min(count, 24) }, (_, i) => [label(i), tone(look, i)] as const)
      : series.map((_, i) => [nameOf(i), tone(look, i)] as const);
    let x = 12,
      row = 0;
    for (const [text, colour] of items) {
      const short = shorten(text, Math.min(160, width - 48)),
        room = wide(short) + 30;
      if (x + room > width && x > 12) {
        x = 12;
        row++;
      }
      if ((row + 1) * 18 > height / 3) break;
      out.legend.push({ x, y: row, text: short, colour });
      x += room;
    }
    const rows = (out.legend.at(-1)?.y ?? 0) + 1;
    bottom -= rows * 18;
    for (const item of out.legend) item.y = bottom + 8 + item.y * 18;
    bottom -= 4;
  }
  const top = look.title ? 40 : 14;
  if (!count || !series.length) return out;
  if (pie) {
    const values = series[0]!.values.map((v) => Math.max(0, v ?? 0)),
      sum = values.reduce((a, b) => a + b, 0);
    const r = Math.max(10, Math.min(width - 32, bottom - top) / 2),
      cx = width / 2,
      cy = (top + bottom) / 2;
    let angle = -Math.PI / 2;
    for (const [i, value] of values.entries()) {
      if (!value || !sum) continue;
      const share = value / sum,
        next = angle + share * Math.PI * 2,
        spot = (a: number, d = r) => at(cx + Math.cos(a) * d) + ' ' + at(cy + Math.sin(a) * d);
      out.slices.push({
        colour: tone(look, i),
        tip: `${label(i)}: ${number(value)} (${(share * 100).toFixed(1)}%)`,
        path:
          share > 0.9999
            ? `M${cx} ${cy - r}A${r} ${r} 0 1 1 ${cx - 0.01} ${cy - r}Z`
            : `M${at(cx)} ${at(cy)}L${spot(angle)}A${at(r)} ${at(r)} 0 ${share > 0.5 ? 1 : 0} 1 ${spot(next)}Z`,
      });
      if (look.values && share >= 0.05) {
        const mid = (angle + next) / 2;
        out.words.push({
          x: at(cx + Math.cos(mid) * r * 0.66),
          y: at(cy + Math.sin(mid) * r * 0.66 + 4),
          text: Math.round(share * 100) + '%',
          anchor: 'middle',
        });
      }
      angle = next;
    }
    return out;
  }
  const all = series.flatMap((s) => s.values).filter((v): v is number => v != null);
  let low = Math.min(...all),
    high = Math.max(...all);
  if (!all.length) [low, high] = [0, 1];
  if (kind === 'Stacked') {
    const sums = (sign: number) =>
      Array.from({ length: count }, (_, i) => series.reduce((a, s) => a + Math.max(0, sign * (s.values[i] ?? 0)), 0) * sign);
    low = Math.min(0, ...sums(-1));
    high = Math.max(0, ...sums(1));
  } else if (!['Line', 'Scatter'].includes(kind) || (high > 0 && low > 0 && (high - low) / high > 1 / 6)) {
    low = Math.min(0, low);
    high = Math.max(0, high);
  } else if (high < 0 && (low - high) / low > 1 / 6) high = 0;
  const from = look.min ?? low,
    to = look.max ?? high;
  const steps = ticks(from, to, flat ? width / 90 : (bottom - top) / 42);
  const least = look.min ?? steps[0]!,
    most = look.max ?? steps.at(-1)!;
  const shown = steps.filter((n) => n >= least && n <= most);
  const text = (n: number) => mark(n, Math.max(Math.abs(least), Math.abs(most)));
  const side = Math.max(
    ...(flat
      ? Array.from({ length: Math.min(count, 200) }, (_, i) => Math.min(width / 3, wide(label(i))))
      : shown.map((n) => wide(text(n)))),
  );
  const [below, beside] = flat ? [look.yTitle, look.xTitle] : [look.xTitle, look.yTitle];
  const left = 14 + (beside ? 18 : 0) + side + 8;
  if (below) {
    out.titles.y = bottom - 2;
    bottom -= 18;
  }
  bottom -= 20;
  const plot = (out.plot = { x: left, y: top, width: Math.max(10, width - left - 18), height: Math.max(10, bottom - top) });
  if (below) out.titles.x = plot.x + plot.width / 2;
  if (beside) out.titles.side = plot.y + plot.height / 2;
  const clip = (n: number) => Math.min(Math.max(n, least), most);
  const share = (n: number) => (clip(n) - least) / (most - least || 1);
  const reach = (n: number) => (flat ? plot.x + share(n) * plot.width : plot.y + plot.height - share(n) * plot.height);
  const zero = reach(0);
  for (const n of shown) {
    const p = at(reach(n)),
      base = n === 0;
    out.grid.push(
      flat
        ? { x1: p, x2: p, y1: plot.y, y2: plot.y + plot.height, base }
        : { x1: plot.x, x2: plot.x + plot.width, y1: p, y2: p, base },
    );
    out.words.push(
      flat
        ? { x: p, y: plot.y + plot.height + 16, text: text(n), anchor: 'middle' }
        : { x: plot.x - 8, y: p + 4, text: text(n), anchor: 'end' },
    );
  }
  if (kind === 'Scatter') {
    const places = data.places.filter((v): v is number => v != null);
    if (!places.length) return out;
    const across = ticks(Math.min(...places), Math.max(...places), plot.width / 80);
    const [a, b] = [across[0]!, across.at(-1)!];
    const px = (n: number) => plot.x + ((n - a) / (b - a || 1)) * plot.width;
    for (const n of across)
      out.words.push({
        x: at(px(n)),
        y: plot.y + plot.height + 16,
        text: mark(n, Math.max(Math.abs(a), Math.abs(b))),
        anchor: 'middle',
      });
    for (const [i, s] of series.entries()) {
      const points = s.values.flatMap((y, j) => {
        const x = data.places[j];
        return x == null || y == null || y < least || y > most ? [] : [{ x, y }];
      });
      for (const p of points)
        out.dots.push({
          x: at(px(p.x)),
          y: at(reach(p.y)),
          colour: tone(look, i),
          tip: `${nameOf(i)}: ${number(p.x)}, ${number(p.y)}`,
        });
      if (look.trend) line(points, px);
    }
    return out;
  }
  function line(points: { x: number; y: number }[], px: (n: number) => number) {
    const f = trend(points);
    if (!f) return;
    const xs = points.map((p) => p.x),
      ends = [Math.min(...xs), Math.max(...xs)].map((x) =>
        flat ? `${at(reach(f(x)))} ${at(px(x))}` : `${at(px(x))} ${at(reach(f(x)))}`,
      );
    out.trends.push('M' + ends.join('L'));
  }
  const band = (flat ? plot.height : plot.width) / count,
    start = flat ? plot.y : plot.x,
    middle = (i: number) => start + (i + 0.5) * band;
  // Only as many labels as there is room for.
  const every = flat
    ? Math.ceil(15 / band)
    : Math.ceil(Math.min(90, Math.max(...Array.from({ length: Math.min(count, 200) }, (_, i) => wide(label(i)))) + 10) / band);
  for (let i = 0; i < count; i++) {
    out.bands.push(
      flat
        ? { x: plot.x, y: start + i * band, width: plot.width, height: band }
        : { x: start + i * band, y: plot.y, width: band, height: plot.height },
    );
    if (i % every) continue;
    out.words.push(
      flat
        ? { x: plot.x - 8, y: at(middle(i) + 4), text: shorten(label(i), width / 3), anchor: 'end' }
        : { x: at(middle(i)), y: plot.y + plot.height + 16, text: shorten(label(i), band * every - 6), anchor: 'middle' },
    );
  }
  if (['Column', 'Bar', 'Stacked'].includes(kind)) {
    const stack = kind === 'Stacked',
      n = stack ? 1 : series.length,
      gap = band > n * 6 ? 2 : 0,
      thick = Math.max(1, Math.min(24, (band * 0.76 - gap * (n - 1)) / n)),
      group = thick * n + gap * (n - 1);
    for (let i = 0; i < count; i++) {
      let [up, down] = [0, 0];
      for (const [j, s] of series.entries()) {
        const v = s.values[i];
        if (v == null) continue;
        const base = stack ? (v < 0 ? down : up) : 0;
        if (stack) v < 0 ? (down += v) : (up += v);
        const a = reach(base),
          b = reach(base + v),
          length = Math.max(0, Math.abs(b - a) - (stack && base ? 2 : 0)),
          low = Math.min(a, b) + (stack && base && (flat ? v > 0 : v < 0) ? 2 : 0),
          across = middle(i) - group / 2 + (stack ? 0 : j * (thick + gap));
        if (length)
          out.bars.push({
            ...(flat
              ? { x: at(low), y: at(across), width: at(length), height: at(thick) }
              : { x: at(across), y: at(low), width: at(thick), height: at(length) }),
            colour: tone(look, j),
            end: stack ? '' : flat ? (v < 0 ? 'left' : 'right') : v < 0 ? 'bottom' : 'top',
          });
        if (!look.values) continue;
        const words = number(v),
          room = stack ? length > 14 && wide(words) < thick + 6 : flat ? thick + gap >= 11 : wide(words) <= (band / n) * 1.1;
        if (!room || v < least || v > most) continue;
        out.words.push(
          stack
            ? { x: at(middle(i)), y: at(low + length / 2 + 4), text: words, anchor: 'middle' }
            : flat
              ? { x: at(b + (v < 0 ? -5 : 5)), y: at(across + thick / 2 + 4), text: words, anchor: v < 0 ? 'end' : 'start' }
              : { x: at(across + thick / 2), y: at(b + (v < 0 ? 13 : -5)), text: words, anchor: 'middle' },
        );
      }
    }
  } else {
    for (const [j, s] of series.entries()) {
      const runs: { x: number; y: number }[][] = [[]];
      for (const [i, v] of s.values.entries()) {
        if (v == null) runs.push([]);
        else runs.at(-1)!.push({ x: at(middle(i)), y: at(reach(v)) });
      }
      for (const run of runs.filter((r) => r.length)) {
        const path = 'M' + run.map((p) => p.x + ' ' + p.y).join('L');
        out.lines.push({
          path,
          colour: tone(look, j),
          ...(kind === 'Area' ? { area: `${path}L${run.at(-1)!.x} ${at(zero)}L${run[0]!.x} ${at(zero)}Z` } : {}),
        });
        // A value without neighbours has no line.
        if (run.length === 1) out.dots.push({ ...run[0]!, colour: tone(look, j), tip: '' });
      }
      if (look.values && count * series.length <= 16)
        for (const [i, v] of s.values.entries())
          if (v != null) out.words.push({ x: at(middle(i)), y: at(reach(v) - 8), text: number(v), anchor: 'middle' });
    }
  }
  if (look.trend && ['Column', 'Bar', 'Line'].includes(kind))
    for (const s of series)
      line(
        s.values.flatMap((y, x) => (y == null ? [] : [{ x, y }])),
        middle,
      );
  return out;
}

const cells = /^\$?([a-z]{1,3})\$?([1-9]\d{0,6})(?::\$?([a-z]{1,3})\$?([1-9]\d{0,6}))?$/i;
const column = (s: string) => [...s.toUpperCase()].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0);
/** The rows and columns of an address such as A1:C9. */
export function area(text: string) {
  const m = cells.exec(text.trim());
  if (!m) return;
  const [a, b] = [Number(m[2]), Number(m[4] ?? m[2])],
    [c, d] = [column(m[1]!), column(m[3] ?? m[1]!)];
  if (Math.max(a, b) > 1_048_576 || Math.max(c, d) > 16_384) return;
  return { firstRow: Math.min(a, b), lastRow: Math.max(a, b), firstColumn: Math.min(c, d), lastColumn: Math.max(c, d) };
}
/** Why these cells can't be such a chart, in a sentence for people. */
export function problem(look: Look): string {
  const rows = look.lastRow - look.firstRow + 1,
    columns = look.lastColumn - look.firstColumn + 1;
  const points = (look.across ? columns : rows) - Number(look.names),
    series = (look.across ? rows : columns) - Number(look.labels);
  if (points < 1 || series < 1) return 'Choose more cells. There are no numbers besides the names.';
  if (look.kind === 'Pie' && series > 1) return 'A pie shows one series. Choose one column of numbers.';
  if (series > 8 || points > 1000) return 'Choose up to 8 series with 1,000 values each.';
  if (look.kind === 'Scatter' && !look.labels) return 'Points need numbers in the first line of cells for their place.';
  if (look.min != null && look.max != null && look.min >= look.max) return 'The lowest value must be below the highest.';
  return '';
}
