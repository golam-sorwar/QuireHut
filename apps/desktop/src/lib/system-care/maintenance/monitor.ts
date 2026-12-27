import type { CareVitals } from '@/bindings/CareVitals';
import { previewWeek } from './model';

export const historyLimit = 20;
export type Interval = 1 | 5 | 15 | 'weekly';

export function nextReview(interval: Interval, due: number, now: number) {
  // At most one reading after a missed interval. Advance weekly checks by the local calendar.
  if (interval === 'weekly') return previewWeek(now, due).next?.getTime() ?? null;
  return now + interval * 60_000;
}

export function blocked(reading: CareVitals, mainsOnly: boolean) {
  if (reading.activeCount || reading.running) return 'Waiting for jobs or transfers to finish.';
  if (reading.unsavedCount || reading.draftCount) return 'Waiting for unsaved work or drafts.';
  if (mainsOnly && reading.onBattery === null) return 'External power cannot be confirmed.';
  if (mainsOnly && reading.onBattery) return 'Waiting for external power.';
  return '';
}

export interface SpaceWarning {
  open: boolean;
  last: 'low' | 'enough' | null;
}

export function observeSpace(previous: SpaceWarning, free: number | null, minimum: number): SpaceWarning {
  if (free === null || !Number.isSafeInteger(free) || free < 0) return { open: previous.open, last: null };
  if (free < minimum) return { open: previous.open || previous.last === 'low' || free === 0, last: 'low' };
  return { open: previous.open && previous.last !== 'enough', last: 'enough' };
}

export interface ReviewEntry {
  due: number;
  checked: number;
  outcome: 'Deferred' | 'Unavailable' | 'Checked' | 'Warning' | 'Recovered';
  detail: string;
}

export function recordReview(history: readonly ReviewEntry[], entry: ReviewEntry) {
  const prior = history[0];
  if (
    entry.outcome === 'Deferred' &&
    prior?.due === entry.due &&
    prior.outcome === entry.outcome &&
    prior.detail === entry.detail
  )
    return [entry, ...history.slice(1, historyLimit)];
  return [entry, ...history.slice(0, historyLimit - 1)];
}
