import { papers } from './papers';
import type { Values } from './tools';
import type { PageSlot } from '@/bindings/PageSlot';

export type Placement = { zoom: number; x: number; y: number };

const shapes: Record<string, [number, number]> = { ...papers, '4:5': [480, 600], '9:16': [540, 960], '16:9': [960, 540] };
const presets: Record<string, [number, number]> = {
  '2-side': [2, 1],
  '2-stack': [1, 2],
  '3-row': [3, 1],
  '3-stack': [1, 3],
  '4-grid': [2, 2],
  '5-grid': [3, 2],
  '6-grid': [3, 2],
  '7-grid': [4, 2],
  '8-grid': [4, 2],
  '9-grid': [3, 3],
};

export function sheetLayout(v: Values) {
  const shape = String(v.paper ?? 'a4');
  const [a, b] = Object.hasOwn(shapes, shape) ? shapes[shape]! : papers.a4!;
  const [width, height] = v.landscape === 'landscape' ? [b, a] : [a, b];
  const key = String(v.arrangement ?? 'grid');
  const [columns, rows] = Object.hasOwn(presets, key) ? presets[key]! : [Number(v.columns ?? 3), Number(v.rows ?? 4)];
  const gap = Math.max(0, Number(v.gap ?? 12));
  const w = (width - gap * (columns + 1)) / columns;
  const h = (height - gap * (rows + 1)) / rows;
  const valid = [columns, rows].every((n) => Number.isSafeInteger(n) && n > 0) && columns * rows > 1 && w >= 5 && h >= 5;
  const count = !valid ? 0 : key === '5-grid' ? 5 : key === '7-grid' ? 7 : columns * rows;
  const cell = (i: number) => ({ x: gap + (i % columns) * (w + gap), y: gap + Math.floor(i / columns) * (h + gap), w, h });
  // PDF slots start at the bottom left. Odd presets leave the last place empty on each sheet.
  const slots: PageSlot[] =
    count && count < columns * rows
      ? Array.from({ length: count }, (_, i) => {
          const place = cell(i);
          return { ...place, y: height - place.y - h };
        })
      : [];
  return { width, height, columns, rows, gap, slots, count, cell };
}

export function position(raw: unknown): Placement {
  const clamp = (n: unknown, fallback: number, min: number, max: number) =>
    typeof n === 'number' && Number.isFinite(n) ? Math.min(max, Math.max(min, n)) : fallback;
  const p = raw && typeof raw === 'object' ? raw : {};
  return {
    zoom: clamp('zoom' in p ? p.zoom : undefined, 1, 0.2, 8),
    x: clamp('x' in p ? p.x : undefined, 0, -1, 1),
    y: clamp('y' in p ? p.y : undefined, 0, -1, 1),
  };
}

export function photoPlaces(v: Values, files: { handle: string }[]): Record<string, Placement> {
  const map: Record<string, Placement> = {};
  if (!v.placements) return map;
  try {
    const raw: unknown = JSON.parse(String(v.placements));
    if (!raw || typeof raw !== 'object') return map;
    for (const [i, file] of files.entries()) {
      const item: unknown = Array.isArray(raw) ? raw[i] : Reflect.get(raw, file.handle);
      if (item) map[file.handle] = position(item);
    }
  } catch {
    return {};
  }
  return map;
}
