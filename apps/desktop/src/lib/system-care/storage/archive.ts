import type { CareFolder } from '@/bindings/CareFolder';
import { comparisonPoint } from './model';

export const archiveLabels = {
  work: 'Working list only',
  archive: 'Archive list only',
  different: 'Different',
  same: 'Same size',
} as const;
export type ArchiveStatus = keyof typeof archiveLabels;

export function compareListings(work: CareFolder, archive: CareFolder) {
  // A shortened name, inaccessible entry or repeated link can mimic an absent copy.
  if (!comparisonPoint(1, work)?.rows || !comparisonPoint(1, archive)?.rows) return null;
  const left = new Map(work.rows.map((r) => [r.name, r]));
  const right = new Map(archive.rows.map((r) => [r.name, r]));
  const counts = { work: 0, archive: 0, different: 0, same: 0 };
  const rows = [];
  for (const name of new Set([...left.keys(), ...right.keys()])) {
    const a = left.get(name),
      b = right.get(name);
    const status: ArchiveStatus = !a
      ? 'archive'
      : !b
        ? 'work'
        : a.directory !== b.directory || a.files !== b.files || a.logical !== b.logical
          ? 'different'
          : 'same';
    counts[status]++;
    rows.push({ name, status, work: a, archive: b });
  }
  return { counts, rows };
}
