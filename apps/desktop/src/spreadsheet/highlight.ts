import { edgeImages, edgesOf, sides } from './borders';
import type { SheetView } from './view';
import type { Style } from './edit';
import type { SheetLook } from '@/bindings/SheetLook';

export const conditions = {
  greater: 'Greater than',
  less: 'Less than',
  contains: 'Text contains',
  duplicate: 'Duplicate values',
  highest: 'Highest value',
  lowest: 'Lowest value',
  scale: 'Colour scale',
} as const;
export type Highlight = { kind: keyof typeof conditions; value: string; fill: string };

// Limit the number of new workbook styles, even for thousands of unique numbers.
function shade(colour: string, n: number, low: number, high: number) {
  if (high === low) return colour;
  const scale = Math.max(Math.abs(high), Math.abs(low));
  const relative = (n / scale - low / scale) / (high / scale - low / scale);
  const fraction = 0.15 + (0.85 * Math.round(relative * 31)) / 31;
  return (
    '#' +
    [1, 3, 5]
      .map((i) => {
        const v = parseInt(colour.slice(i, i + 2), 16);
        return Math.round(255 + (v - 255) * fraction)
          .toString(16)
          .padStart(2, '0');
      })
      .join('')
  );
}
export function contrast(fill: string) {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const n = parseInt(fill.slice(i, i + 2), 16) / 255;
    return n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b! > 0.179 ? '#111111' : '#ffffff';
}

// Work only with the visible grid positions. The editor resolves their source addresses
// once it has checked every matching cell for merged areas and imported formulas.
export function highlights(view: SheetView, { kind, value, fill }: Highlight) {
  return highlightRange(view.selection, (row, col) => view.cell(view.rows[row - 1]!, view.columns[col - 1]!), {
    kind,
    value,
    fill,
  });
}
export function highlightRange(
  { firstRow, lastRow, firstColumn, lastColumn }: SheetView['selection'],
  read: (row: number, column: number) => { text: string; raw: string; kind: string } | undefined,
  { kind, value, fill }: Highlight,
) {
  if ((lastRow - firstRow + 1) * (lastColumn - firstColumn + 1) > 10000) throw Error('Select up to 10,000 cells to highlight.');
  if (!/^#[a-f0-9]{6}$/i.test(fill)) throw Error('Choose a fill colour.');
  const needle = value.trim().toLowerCase();
  const threshold = Number(needle);
  if (
    (kind === 'less' || kind === 'greater') &&
    (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(needle) || !Number.isFinite(threshold))
  )
    throw Error('Enter a number to compare.');
  if (kind === 'contains' && !needle) throw Error('Enter text to find.');
  const cells: { r: number; c: number; n: number; text: string }[] = [];
  const distinct = new Set<string>(),
    repeated = new Set<string>();
  let high = -Infinity,
    low = Infinity;
  for (let r = firstRow; r <= lastRow; r++) {
    for (let c = firstColumn; c <= lastColumn; c++) {
      const cell = read(r, c);
      if (!cell?.text.trim()) continue;
      let text = '',
        n = Number.NaN;
      if (kind === 'duplicate' || kind === 'contains') {
        text = cell.text.toLowerCase();
        if (kind === 'duplicate') {
          if (distinct.has(text)) repeated.add(text);
          else distinct.add(text);
        }
      } else {
        if (cell.kind !== 'number' || !cell.raw.trim()) continue;
        n = Number(cell.raw);
        if (!Number.isFinite(n)) continue;
        low = Math.min(low, n);
        high = Math.max(high, n);
      }
      cells.push({ r, c, n, text });
    }
  }
  return cells
    .filter(({ n, text }) => {
      switch (kind) {
        case 'greater':
          return n > threshold;
        case 'less':
          return n < threshold;
        case 'highest':
          return n === high;
        case 'lowest':
          return n === low;
        case 'duplicate':
          return repeated.has(text);
        case 'contains':
          return text.includes(needle);
        case 'scale':
          return true;
      }
    })
    .map(({ r, c, n }) => {
      const colour = kind === 'scale' ? shade(fill, n, low, high) : fill;
      return { r, c, style: { fill: colour, colour: contrast(colour) } };
    });
}
/** Workbooks are read in screen pixels. People choose sizes in points. */
export const points = (pixels: number) => {
  const n = Math.round(pixels * 0.75);
  return n >= 6 && n <= 96 ? n : undefined;
};
/** What a cell of a file has besides its font, colours and place. */
export function fromFile(look: SheetLook): Style {
  const style: Style = {};
  if (look.wrap) style.wrap = true;
  if (look.turn) style.turn = look.turn;
  if (look.tick) style.tick = true;
  sides.forEach((side, i) => {
    const line = look.edges?.[i];
    if (line) style[`border${side}`] = line;
  });
  return style;
}
/** How a cell looks with its own changes on top of what the file says. */
export function drawn(look: Partial<SheetLook> | undefined, local?: Style) {
  const base = local?.reset ? undefined : look;
  const style = { ...base, ...local };
  const line = [style.underline && 'underline', style.strike && 'line-through'].filter(Boolean).join(' ');
  return {
    ...style,
    fill: style.fill === 'none' ? undefined : style.fill,
    colour: style.colour === 'auto' ? undefined : style.colour,
    pixels: local?.size ? (local.size * 4) / 3 : base?.size,
    line: line || undefined,
    images: edgeImages(edgesOf(base?.edges, local)),
    place: local?.valign === 'bottom' ? 'end' : style.valign === 'top' ? 'start' : undefined,
  };
}
export function appearance(view: SheetView, local?: Style): Style {
  const { firstRow, firstColumn } = view.selection;
  const source = view.cell(view.rows[firstRow - 1]!, view.columns[firstColumn - 1]!);
  const look = view.sheet.looks[source?.look ?? 0];
  const result: Style = {};
  if (look) {
    result.bold = look.bold;
    result.italic = look.italic;
    if (/^[\p{L}\p{N} -]{1,64}$/u.test(look.font)) result.font = look.font;
    const size = points(look.size);
    if (size) result.size = size;
    for (const k of ['fill', 'colour'] as const) {
      const value = look[k];
      if (value && /^#[a-f0-9]{6}$/i.test(value)) result[k] = value;
    }
    if (look.align === 'left' || look.align === 'right' || look.align === 'center') result.align = look.align;
    result.underline = look.underline;
    result.strike = look.strike;
    if (look.valign === 'top' || look.valign === 'center') result.valign = look.valign;
    Object.assign(result, fromFile(look));
  }
  return local?.reset ? { ...local } : { ...result, ...local };
}
