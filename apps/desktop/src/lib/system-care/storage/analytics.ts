import type { SystemCareSnapshot } from '../contract';
import { known, type Reading } from './model';

type Entry = NonNullable<SystemCareSnapshot['folder']>['rows'][number];
interface Area {
  row: Entry | null;
  size: number;
}
interface Tile extends Area {
  x: number;
  y: number;
  width: number;
  height: number;
}

// Bisect the longer edge at the weight nearest half. Include bytes omitted from the table
// so a partial listing cannot make a handful of files look like the entire folder.
export function storageMap(rows: readonly Entry[], total: number, aspect = 3): Tile[] {
  if (!known(total) || total === 0) return [];
  const ranked = rows.filter((row) => known(row.logical) && row.logical > 0).sort((a, b) => b.logical - a.logical);
  if (!ranked.length || ranked.reduce((sum, row) => sum + row.logical, 0) > total) return [];
  const areas: Area[] = ranked
    .slice(0, 8)
    .filter((row, i) => row.logical >= total * 0.04 || (ranked[0]!.logical < total * 0.04 && i < 4))
    .map((row) => ({ row, size: row.logical }));
  const rest = total - areas.reduce((sum, area) => sum + area.size, 0);
  if (rest) areas.push({ row: null, size: rest });
  const tiles: Tile[] = [];
  function divide(group: Area[], size: number, x: number, y: number, width: number, height: number) {
    if (group.length === 1) {
      tiles.push({ ...group[0]!, x, y, width, height });
      return;
    }
    let split = 1,
      before = group[0]!.size;
    while (split < group.length - 1 && Math.abs(before + group[split]!.size - size / 2) < Math.abs(before - size / 2)) {
      before += group[split]!.size;
      split++;
    }
    const horizontal = width * aspect >= height;
    const dx = horizontal ? (width * before) / size : 0;
    const dy = horizontal ? 0 : (height * before) / size;
    divide(group.slice(0, split), before, x, y, horizontal ? dx : width, horizontal ? height : dy);
    divide(group.slice(split), size - before, x + dx, y + dy, width - dx, height - dy);
  }
  divide(areas, total, 0, 0, 100, 100);
  return tiles;
}

// A very small slice is a better list item than an unreadable strip.
// Keep exact proportions among the displayed blocks and account for the rest beside them.
export function driveTiles(rows: readonly Entry[]): Tile[] {
  const ranked = rows
    .filter((row) => known(row.logical) && row.logical > 0)
    .sort((a, b) => b.logical - a.logical)
    .slice(0, 8);
  while (ranked.length) {
    const total = ranked.reduce((n, row) => n + row.logical, 0);
    const tiles = storageMap(ranked, total, 1.42);
    if (tiles.length && tiles.every((t) => t.row && t.width >= 19 && t.height >= 20)) return tiles;
    ranked.pop();
  }
  return [];
}

export type Metric = 'logical' | 'free';

export function historyBars(readings: readonly Reading[], metric: Metric) {
  const scale = Math.max(1, ...readings.map((row) => (known(row[metric]) ? row[metric] : 0)));
  return [...readings].reverse().map((row, i, all) => {
    const value = row[metric],
      prev = all[i - 1];
    const partial = metric === 'logical' && row.partial;
    const change =
      prev && prev.at < row.at && known(value) && known(prev[metric]) && !partial && (metric === 'free' || !prev.partial)
        ? value - prev[metric]
        : null;
    return { at: row.at, value, partial, change, percent: known(value) ? (value / scale) * 100 : null };
  });
}
