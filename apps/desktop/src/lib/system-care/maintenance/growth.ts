import type { CareTotals } from '@/bindings/CareTotals';

const day = 86_400_000;
const parts = [
  ['caches', 'App and developer caches'],
  ['browser', 'Browser caches'],
  ['held', 'Files in Recovery'],
] as const;

/** Compare a total only with the same total of an earlier check. A check that could not read it does not count. */
export function grown(totals: readonly CareTotals[]) {
  return parts.flatMap(([key, label]) => {
    const rows = totals.flatMap((row) => (row[key] == null ? [] : [{ at: row.at, bytes: row[key] }])).sort((a, b) => a.at - b.at);
    const last = rows.at(-1);
    const first = last && rows.find((row) => last.at - row.at <= 60 * day);
    if (!last || !first || last.at - first.at < 7 * day || last.bytes - first.bytes < 100_000_000) return [];
    return [{ label, bytes: last.bytes - first.bytes, since: first.at }];
  });
}
