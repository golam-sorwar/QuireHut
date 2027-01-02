import type { Operation } from '@/bindings/Operation';
import type { Label, Logo, Shape, Studio } from './studio';

export interface Layer {
  id: number;
  order: number;
  hidden: boolean;
  locked: boolean;
  group: number;
}
export interface Placed {
  layer?: Layer;
}
export type Item =
  | { kind: 'text'; item: Label; index: number }
  | { kind: 'shape'; item: Shape; index: number }
  | { kind: 'picture'; item: Logo; index: number };

/** Older projects had one fixed order. Preserve it until the first layer edit. */
export function layers(s: Studio): Item[] {
  const items: Item[] = [
    ...s.shapes.map((item, index) => ({ kind: 'shape' as const, item, index })),
    ...[s.logo, ...s.pictures].flatMap((item, index) => (item ? [{ kind: 'picture' as const, item, index }] : [])),
    ...s.labels.map((item, index) => ({ kind: 'text' as const, item, index })),
  ];
  return items.sort((a, b) => (a.item.layer?.order ?? Infinity) - (b.item.layer?.order ?? Infinity));
}
export function arrange(s: Studio, selected?: Item, by = 0) {
  const items = layers(s);
  let id = items.reduce((largest, { item }) => Math.max(largest, item.layer?.id ?? 0), 0);
  const position = items.findIndex((row) => row.item === selected?.item);
  if (position >= 0 && position + by >= 0 && position + by < items.length) {
    items.splice(position + by, 0, ...items.splice(position, 1));
  }
  items.forEach(({ item }, order) => {
    if (!item.layer) item.layer = { id: ++id, order, locked: false, hidden: false, group: 0 };
    else item.layer.order = order;
  });
}
export function layerOperations(s: Studio, firstPicture: number): Operation[] {
  const out: Operation[] = [];
  for (const row of layers(s)) {
    if (row.item.layer?.hidden) continue;
    if (row.kind === 'picture') {
      const { file: _, layer: _layer, ...place } = row.item;
      out.push({ op: 'picture-overlay', input: firstPicture + row.index - (s.logo ? 0 : 1), ...place });
    } else if (row.kind === 'shape') {
      const { layer: _, ...shape } = row.item;
      out.push({ op: 'shape-overlay', ...shape, fill: shape.fill ?? undefined });
    } else if (row.item.text.trim()) {
      const { layer: _, ...label } = row.item;
      out.push({ op: 'text-overlay', ...label });
    }
  }
  return out;
}

type Member = Item['item'];
type Axis = 'x' | 'y';
export type Layout = 'group' | 'ungroup' | 'align-x' | 'align-y' | 'space-x' | 'space-y';
export const movable = (item: Member) => !item.layer?.locked && !item.layer?.hidden && !('tile' in item && item.tile);

/** Anchors and vertices use the same normalized frame. Clamp a group once to preserve spacing. */
function limits(items: Member[], axis: Axis) {
  let min = Infinity,
    max = -Infinity;
  for (const item of items) {
    for (const point of 'points' in item ? item.points : [item]) {
      min = Math.min(min, point[axis]);
      max = Math.max(max, point[axis]);
    }
  }
  return { min, max, centre: (min + max) / 2 };
}
function shift(items: Member[], axis: Axis, amount: number) {
  if (!amount) return;
  for (const item of items) {
    if ('points' in item) item.points = item.points.map((p) => ({ ...p, [axis]: p[axis] + amount }));
    else item[axis] += amount;
  }
}
export function translate(rows: Item[], item: Member, dx: number, dy: number) {
  const group = item.layer?.group;
  const members = group ? rows.filter((r) => r.item.layer?.group === group).map((r) => r.item) : [item];
  if (!members.length || !members.every(movable)) return false;
  for (const axis of ['x', 'y'] as const) {
    const { min, max } = limits(members, axis);
    shift(members, axis, Math.min(1 - max, Math.max(-min, axis === 'x' ? dx : dy)));
  }
  return true;
}

/** One request changes the complete selection or none of it. Alignment uses the midpoint of the outer centres. */
export function layout(s: Studio, selection: Item[], operation: Layout) {
  if (!selection.length) return false;
  if (operation === 'ungroup') {
    const groups = new Set(selection.map((row) => row.item.layer?.group).filter(Boolean));
    for (const { item } of layers(s)) if (item.layer && groups.has(item.layer.group)) item.layer.group = 0;
    return !!groups.size;
  }
  if (selection.length < 2 || selection.some((r) => !movable(r.item) || !!r.item.layer?.group)) return false;
  if (operation === 'group') {
    arrange(s);
    const group = layers(s).reduce((max, row) => Math.max(max, row.item.layer!.group), 0) + 1;
    for (const { item } of selection) item.layer!.group = group;
    return true;
  }
  const axis = operation.endsWith('x') ? 'x' : 'y';
  const ranked = selection.map(({ item }) => ({ item, ...limits([item], axis) })).sort((a, b) => a.centre - b.centre);
  const first = ranked[0]!.centre,
    last = ranked.at(-1)!.centre;
  const spacing = operation.startsWith('space');
  if (spacing && ranked.length < 3) return false;
  const deltas = ranked.map((point, i) => first + (last - first) * (spacing ? i / (ranked.length - 1) : 0.5) - point.centre);
  if (ranked.some((point, i) => point.min + deltas[i]! < -1e-8 || point.max + deltas[i]! > 1 + 1e-8)) return false;
  ranked.forEach(({ item }, i) => shift([item], axis, deltas[i]!));
  return true;
}
