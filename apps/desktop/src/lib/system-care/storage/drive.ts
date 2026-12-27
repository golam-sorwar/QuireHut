import type { CareRow } from '@/bindings/CareRow';
import type { CareFolder } from '@/bindings/CareFolder';
import { known } from './model';

export function blockIcon(title: string) {
  if (/photo|picture|image|camera|\.jpe?g$|\.png$/i.test(title)) return 'photo';
  if (/music|movie|video|\.mp4$|\.mov$/i.test(title)) return 'video';
  if (/document|desktop|\.pdf$/i.test(title)) return 'document';
  if (/cargo|nuget|pip /i.test(title)) return 'package';
  if (/project|npm |gradle|source code|model/i.test(title)) return 'code';
  if (/archive|install|package|\.pkg$|\.dmg$/i.test(title)) return 'package';
  if (/app|browser|temp|cache/i.test(title)) return 'apps';
  if (/system|other|unclassified/i.test(title)) return 'gear';
  return 'folder';
}

interface Group {
  kind: string;
  bytes: number;
  selected: boolean;
  safety: string;
  picked: number;
  key: string;
}

// Suggest only reviewed cache groups. No personal files or leftover plans are ever ticked here.
export function towardsGoal(groups: Group[], goal: number, selected: number) {
  if (!known(goal) || !known(selected) || goal <= selected) return [];
  const options = groups
    .filter(
      (g) => !g.selected && !g.picked && g.kind === 'cleanup' && g.safety === 'Rebuilds itself' && known(g.bytes) && g.bytes > 0,
    )
    .sort((a, b) => a.bytes - b.bytes);
  const keys: string[] = [];
  let remaining = goal - selected;
  while (remaining > 0 && options.length) {
    const i = options.findIndex((g) => g.bytes >= remaining);
    const [next] = options.splice(i === -1 ? options.length - 1 : i, 1);
    if (!next) break;
    remaining -= next.bytes;
    keys.push(next.key);
  }
  return keys;
}

export function asRow({ name, logical, files }: { name: string; logical: number; files: number }): CareRow {
  return { name, logical, files, directory: false, allocated: null, skipped: 0 };
}

export function volume(reading: CareFolder | null) {
  if (
    !reading ||
    !known(reading.free) ||
    reading.capacity === undefined ||
    !known(reading.capacity) ||
    !reading.capacity ||
    reading.capacity < reading.free
  )
    return null;
  const used = reading.capacity - reading.free;
  return { used, percent: (100 * used) / reading.capacity, capacity: reading.capacity, free: reading.free };
}

export function grew(before: CareFolder | null, now: CareFolder | null) {
  if (!before || !now || before.skipped || now.skipped || before.truncated || now.truncated || before.capacity !== now.capacity)
    return [];
  const prior = new Map(before.rows.map((row) => [row.name, row.logical]));
  return now.rows
    .map((row) => ({ name: row.name, bytes: row.logical - (prior.get(row.name) ?? row.logical) }))
    .filter((row) => row.bytes > 0)
    .sort((a, b) => b.bytes - a.bytes);
}
