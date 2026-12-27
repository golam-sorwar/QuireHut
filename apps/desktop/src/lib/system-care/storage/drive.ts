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
  if (/system|other|unclassified|not identified/i.test(title)) return 'gear';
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

export function asRow({
  name,
  logical,
  files,
  allocated,
  modified,
}: {
  name: string;
  logical: number;
  files: number;
  allocated?: number;
  modified?: number;
}): CareRow {
  return { name, logical, files, directory: false, allocated: allocated ?? null, skipped: 0, modified };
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

export const unknownLabel = 'Not identified';
export const smallerLabel = 'Other measured items';

export function coverage(reading: CareFolder | null) {
  const disk = volume(reading);
  const facts = reading?.space;
  if (!disk || !reading || !facts) return null;
  const sum = reading.rows.reduce((n, r) => n + (known(r.allocated) ? r.allocated : 0), 0);
  const reliable =
    !facts.overlap &&
    known(facts.identified) &&
    known(facts.unknown) &&
    facts.identified === sum &&
    facts.identified + facts.unknown === disk.used;
  const identified = reliable ? sum : 0;
  const unknown = disk.used - identified;
  return { identified, unknown, reliable, used: disk.used, enough: disk.used > 0 && identified >= disk.used * 0.8 };
}

export function mapAreas(reading: CareFolder | null, part?: CareRow) {
  const rows = part?.breakdown?.map(asRow) ?? reading?.rows ?? [];
  if (!reading?.space) return rows;
  const allocation = rows
    .map((row) => ({ ...row, logical: known(row.allocated) ? row.allocated : 0 }))
    .sort((a, b) => b.logical - a.logical);
  const fact = coverage(reading);
  if (part || !fact) return allocation;
  const identified = fact.reliable ? allocation : [];
  return [...identified, asRow({ name: unknownLabel, logical: fact.unknown, files: 0 })];
}
