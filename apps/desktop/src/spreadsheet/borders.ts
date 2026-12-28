import type { CSSProperties } from 'vue';
import type { GridRange } from '@/components/grid/grid';
import type { Style } from './edit';

/** The order in which a file and the screen list the sides. */
export const sides = ['Top', 'Right', 'Bottom', 'Left'] as const;
type Side = (typeof sides)[number];
export const lines = [
  ['thin', 'Thin'],
  ['medium', 'Medium'],
  ['thick', 'Thick'],
  ['dashed', 'Dashed'],
  ['dotted', 'Dotted'],
  ['double', 'Double'],
] as const;
export const borderKinds = [
  ['all', 'All borders'],
  ['outer', 'Outside borders'],
  ['inner', 'Inside borders'],
  ['none', 'No borders'],
  ['top', 'Top border'],
  ['bottom', 'Bottom border'],
  ['left', 'Left border'],
  ['right', 'Right border'],
] as const;
export type BorderKind = (typeof borderKinds)[number][0];
/** A style for every selected cell, or one that depends on the place of the cell in the selection. */
export type StyleOf = Style | ((row: number, column: number, area: GridRange) => Style);

/** The style each cell of a selection gets, so that the lines go around or through all of it. */
export function borderStyle(kind: BorderKind, line: string): StyleOf {
  return (r, c, a) => {
    const at: Record<Side, boolean> = {
      Top: r === a.firstRow,
      Right: c === a.lastColumn,
      Bottom: r === a.lastRow,
      Left: c === a.firstColumn,
    };
    const style: Style = {};
    for (const side of sides) {
      if (kind === 'none') style[`border${side}`] = 'none';
      else if (kind === 'all' || (kind === 'inner' ? !at[side] : at[side] && (kind === 'outer' || kind === side.toLowerCase())))
        style[`border${side}`] = line;
    }
    return style;
  };
}
/** The line on each side, from the file and from what was changed since. */
export function edgesOf(file: readonly (string | null)[] | undefined, local?: Style): (string | undefined)[] {
  const all = local?.border === undefined ? undefined : local.border ? 'thin' : 'none';
  return sides.map((side, i) => {
    const line = local?.[`border${side}`] ?? all ?? file?.[i] ?? 'none';
    return line === 'none' ? undefined : line;
  });
}

const thick: Record<string, number> = { thin: 1, dashed: 1, dotted: 1, medium: 2, mediumDashed: 2, thick: 3, double: 3 };
/** Draws the lines inside a cell, over its fill and without moving its text. */
export function edgeImages(edges: readonly (string | undefined)[]) {
  const images: string[] = [],
    sizes: string[] = [],
    places: string[] = [];
  edges.forEach((edge, i) => {
    if (!edge) return;
    const [line = 'thin', named] = edge.split(' ');
    const colour = named && /^#[a-f0-9]{6}$/i.test(named) ? named : 'currentColor';
    const flat = i % 2 === 0;
    const run = flat ? 'to right' : 'to bottom',
      through = flat ? 'to bottom' : 'to right';
    const wide = thick[line] ?? 1;
    images.push(
      line === 'double'
        ? `linear-gradient(${through}, ${colour} 1px, transparent 1px 2px, ${colour} 2px)`
        : line === 'dotted'
          ? `repeating-linear-gradient(${run}, ${colour} 0 1px, transparent 1px 3px)`
          : line.toLowerCase().endsWith('dashed')
            ? `repeating-linear-gradient(${run}, ${colour} 0 4px, transparent 4px 7px)`
            : `linear-gradient(${colour}, ${colour})`,
    );
    sizes.push(flat ? `100% ${wide}px` : `${wide}px 100%`);
    places.push(['0 0', '100% 0', '0 100%', '0 0'][i]!);
  });
  return images.length
    ? {
        backgroundImage: images.join(', '),
        backgroundSize: sizes.join(', '),
        backgroundPosition: places.join(', '),
        backgroundRepeat: 'no-repeat',
      }
    : {};
}

export const turns = [
  [0, 'Level'],
  [45, 'Slanting up'],
  [-45, 'Slanting down'],
  [90, 'Upwards'],
  [-90, 'Downwards'],
  [255, 'Letters below each other'],
] as const;
/** Turns the text of a cell. Only the text itself turns, not the fill or the lines. */
export const turnStyle = (turn = 0): CSSProperties | undefined =>
  turn === 255
    ? { writingMode: 'vertical-lr', textOrientation: 'upright' }
    : turn
      ? { display: 'inline-block', transform: `rotate(${-turn}deg)` }
      : undefined;
