import { bytes } from '@/lib/format';
import type { SystemCareSnapshot } from '../contract';

type Folder = NonNullable<SystemCareSnapshot['folder']>;
type Entry = Folder['rows'][number];
export type SortKey = 'name' | 'logical' | 'allocated' | 'files';
export type Filter = 'all' | 'folders' | 'files' | 'skipped' | 'downloads' | 'installers' | 'old' | 'projects';
export type Colour = 'type' | 'age' | 'growth';
const day = 86_400_000;

export function ageDays(entry: Entry, now: number) {
  return entry.modified !== undefined && known(entry.modified) && entry.modified <= now
    ? Math.floor((now - entry.modified) / day)
    : null;
}

export function matchesView(entry: Entry, filter: Filter, now: number, isDownloads: boolean) {
  const age = ageDays(entry, now);
  switch (filter) {
    case 'projects':
      return entry.directory && !!entry.project;
    case 'installers':
      return (
        !entry.directory && age !== null && age >= 90 && /\.(dmg|pkg|msi|msix|deb|rpm|appinstaller|appimage)$/i.test(entry.name)
      );
    case 'old':
      return !entry.directory && age !== null && age >= 180 && entry.logical >= 100 * 1024 ** 2;
    case 'downloads':
      return isDownloads || (entry.directory && /^downloads$/i.test(entry.name));
    case 'files':
      return !entry.directory;
    case 'folders':
      return entry.directory;
    case 'skipped':
      return entry.skipped > 0;
    default:
      return true;
  }
}

export function tileLabel(entry: Entry, colour: Colour, now: number, changes: Map<string, number> | null) {
  if (colour === 'growth') {
    if (!changes) return { tone: 'unknown', text: 'No comparison' };
    const delta = changes.get(entry.name) ?? 0;
    return { tone: delta === 0 ? 'unknown' : delta > 0 ? 'amber' : 'mint', text: sizeChange(delta) };
  }
  if (colour === 'age') {
    const age = ageDays(entry, now);
    if (age === null) return { tone: 'unknown', text: 'Date unknown' };
    return { tone: age >= 180 ? 'amber' : age >= 30 ? 'ink' : 'mint', text: age === 0 ? 'Changed today' : age + ' days ago' };
  }
  if (entry.directory) return { tone: 'forest', text: entry.project ? 'Project folder' : 'Folder' };
  if (/\.(png|jpe?g|gif|tiff?|bmp|webp|heic|avif|svg)$/i.test(entry.name)) return { tone: 'mint', text: 'Picture' };
  if (/\.(mp[34]|mov|m4[av]|webm|mkv|avi|wav|flac|ogg)$/i.test(entry.name)) return { tone: 'ink', text: 'Media' };
  if (/\.(zip|7z|rar|tar|gz|xz|bz2)$/i.test(entry.name)) return { tone: 'amber', text: 'Archive' };
  return { tone: 'teal', text: 'File' };
}

// The walk may finish even when the display has room for only the largest entries.
export function incomplete(folder: Folder) {
  return folder.skipped > 0 || !!folder.scanLimited || (folder.truncated && !folder.omitted);
}

export function known(size: number | null): size is number {
  return size !== null && Number.isSafeInteger(size) && size >= 0;
}

export function sizeLabel(size: number | null) {
  return known(size) ? bytes(size) : 'Unknown';
}

/** The broker has already accounted for repeated file identities. Labels can collide. */
export function entries(
  rows: readonly Entry[],
  query: string,
  filter: Filter,
  sort: SortKey,
  ascending: boolean,
  at = Date.now(),
  isDownloads = false,
): Entry[] {
  const match = query.trim().toLocaleLowerCase();
  const result = rows.filter((entry) => {
    if (!matchesView(entry, filter, at, isDownloads)) return false;
    return entry.name.toLocaleLowerCase().includes(match);
  });
  return result.sort((left, right) => {
    const a = left[sort],
      b = right[sort];
    if (typeof a === 'string' && typeof b === 'string') {
      return (ascending ? 1 : -1) * a.localeCompare(b, undefined, { numeric: true });
    }
    // A missing measurement is last in either direction.
    const x = typeof a === 'number' && known(a) ? a : null;
    const y = typeof b === 'number' && known(b) ? b : null;
    if (x === null || y === null) return Number(x === null) - Number(y === null);
    return ascending ? x - y : y - x;
  });
}

/** Retain counts only. There is no durable volume identifier or verified copy evidence. */
export interface Reading {
  at: number;
  free: number | null;
  logical: number | null;
  partial: boolean;
}

export function record(history: readonly Reading[], at: number, folder: Folder): Reading[] {
  const reading = {
    at,
    free: folder.free,
    logical: !folder.files && incomplete(folder) ? null : folder.logical,
    partial: incomplete(folder),
  };
  return [reading, ...history.slice(0, 4)];
}

export function freeChange(history: readonly Reading[]): number | null {
  const [current, previous] = history;
  if (!current || !previous || current.at <= previous.at || !known(current.free) || !known(previous.free)) return null;
  return current.free - previous.free;
}

// FAT32 stores a file length in an unsigned 32-bit field. This check is independent
// of free space and never infers a volume type from the host operating system.
export function fat32Limit(fileBytes: number): boolean | null {
  return known(fileBytes) ? fileBytes > 0xffff_ffff : null;
}

export function windowsNameIssue(name: string): string | null {
  if (!name) return null;
  if (name.length > 255) return 'Use a shorter name for Windows.';
  if (/[<>:"/\\|?*\u0000-\u001f]|[ .]$/.test(name)) {
    return 'Use a single Windows filename without reserved characters, trailing spaces or a final dot.';
  }
  if (/^(con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³]) *(?:\.|$)/i.test(name)) return 'Windows reserves this device name.';
  return null;
}

/** Only an explicit comparison point retains labels, in this tab and within one folder grant. */
export interface ComparisonPoint {
  at: number;
  logical: number;
  rows: Map<string, number> | null;
}

export function comparisonPoint(at: number, folder: Folder): ComparisonPoint | null {
  if (incomplete(folder) || !known(folder.logical)) return null;
  if (folder.omitted) return { at, logical: folder.logical, rows: null };
  const rows = new Map<string, number>();
  for (const entry of folder.rows) {
    // Assignment to a name can change between scans of linked files. Display labels can also be
    // shortened, sanitised, or identical for distinct names. In those cases compare totals only.
    if (
      folder.linked ||
      entry.skipped ||
      !known(entry.logical) ||
      rows.has(entry.name) ||
      entry.name.includes('�') ||
      Array.from(entry.name).length >= 180
    ) {
      return { at, logical: folder.logical, rows: null };
    }
    rows.set(entry.name, entry.logical);
  }
  return { at, logical: folder.logical, rows };
}

export function growth(previous: ComparisonPoint | null, current: ComparisonPoint | null) {
  if (!previous || !current || current.at <= previous.at) return null;
  const total = current.logical - previous.logical;
  if (!previous.rows || !current.rows) return { total, changes: null };
  const names = new Set([...previous.rows.keys(), ...current.rows.keys()]);
  const changes = [];
  for (const name of names) {
    const before = previous.rows.get(name),
      after = current.rows.get(name);
    if (before === after) continue;
    changes.push({
      name,
      label: before === undefined ? 'New name' : after === undefined ? 'Name no longer seen' : 'Size changed',
      bytes: (after ?? 0) - (before ?? 0),
    });
  }
  return { total, changes: changes.sort((a, b) => Math.abs(b.bytes) - Math.abs(a.bytes)) };
}

export function sizeChange(delta: number) {
  return delta === 0 ? 'No size change' : bytes(Math.abs(delta)) + (delta > 0 ? ' more' : ' less');
}
