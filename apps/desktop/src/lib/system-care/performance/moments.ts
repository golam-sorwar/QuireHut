import type { CareMonitorStatus } from '@/bindings/CareMonitorStatus';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { TransferStatus } from '@/bindings/TransferStatus';
import { byteUnits } from '@/lib/format';
import { reviewQueue, jobLimit } from './model';

// Long pauses, skipped checks and an old history cannot describe what just happened.
export function recentMoments(status: CareMonitorStatus | null, now: number) {
  const result = [];
  if (!status?.running || status.error) return [];
  const gap = status.settings.intervalMinutes * 120000;
  if (!(gap > 0 && Number.isSafeInteger(gap))) return [];
  let last = now + 1;
  for (const entry of status.history.slice(0, 12)) {
    if (
      entry.reason !== 'checked' ||
      !Number.isFinite(entry.at) ||
      entry.at >= last ||
      last - entry.at > gap ||
      now - entry.at > 3600000
    )
      break;
    result.unshift(entry);
    last = entry.at;
  }
  return result;
}

export function fallingSpace(status: CareMonitorStatus | null, now: number) {
  const rows = recentMoments(status, now).slice(-3);
  if (!status?.settings.minimumGiB || rows.length !== 3) return null;
  const [a, b, c] = rows;
  if (
    a?.free == null ||
    b?.free == null ||
    c?.free == null ||
    ![a.free, b.free, c.free].every((n) => Number.isSafeInteger(n) && n >= 0)
  )
    return null;
  const lost = a.free - c.free;
  return a.free > b.free && b.free > c.free && lost >= byteUnits.GiB
    ? { lost, minutes: Math.max(1, Math.round((c.at - a.at) / 60000)), at: c.at }
    : null;
}

// A matching name is a clue, never a file identity or proof of a lock.
export function busyMatches(
  name: string,
  jobs: ReadonlyMap<string, JobSnapshot>,
  transfers: ReadonlyMap<string, TransferStatus>,
) {
  if (!name.trim() || name.length > 255 || /[\\/]/.test(name)) return null;
  const queue = reviewQueue(jobs);
  const labels = queue.files
    .filter((f) => (f.active || f.phase === 'Held') && jobs.get(f.id)?.items[f.index]?.name === name)
    .map((f) => f.label);
  let count = 0;
  for (const t of transfers.values()) {
    if (++count > jobLimit) break;
    if (['running', 'paused', 'stopping'].includes(t.state) && [t.current, t.from, t.to].includes(name))
      labels.push('Transfer ' + count);
  }
  return { labels, partial: queue.partial || transfers.size > jobLimit };
}
