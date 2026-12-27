import { byteUnits } from '@/lib/format';
import type { SystemCareSnapshot } from '../contract';

export const freshness = 5 * 60_000;

export function stale(snapshot: SystemCareSnapshot, now: number) {
  const age = now - snapshot.observedAt;
  return !Number.isFinite(age) || age < 0 || age >= freshness;
}

export function gib(value: number | null) {
  if (value === null) return 'Unknown';
  if (value > 0 && value < byteUnits.GiB / 1000) return '<0.001 GiB';
  return (value / byteUnits.GiB).toLocaleString(undefined, { maximumFractionDigits: 3 }) + ' GiB';
}

export function estimate(gibibytes: number | null) {
  if (gibibytes === null || gibibytes < 0) return null;
  const bytes = Math.ceil(gibibytes * byteUnits.GiB);
  return Number.isSafeInteger(bytes) ? bytes : null;
}

/** Additional allocations during [start, end). Keep output in the interval until it actually leaves the pool. */
export interface PeakDemand {
  id: string;
  pool: 'output' | 'temporary';
  bytes: number;
  start: number;
  end: number;
}

function peak(demands: readonly PeakDemand[]) {
  const changes = new Map<number, number>();
  const seen = new Map<string, PeakDemand>();
  for (const demand of demands) {
    const { id, start, end, bytes, pool } = demand;
    if (!id || !Number.isFinite(start) || !Number.isFinite(end) || start >= end || !Number.isSafeInteger(bytes) || bytes < 0)
      return null;
    const prior = seen.get(id);
    if (prior) {
      if (prior.bytes !== bytes || prior.start !== start || prior.end !== end || prior.pool !== pool) return null;
      continue;
    }
    seen.set(id, demand);
    changes.set(start, (changes.get(start) ?? 0) + bytes);
    changes.set(end, (changes.get(end) ?? 0) - bytes);
  }
  let current = 0,
    highest = 0;
  for (const [, delta] of [...changes].sort(([a], [b]) => a - b)) {
    current += delta;
    if (!Number.isSafeInteger(current)) return null;
    highest = Math.max(highest, current);
  }
  return highest;
}

function pool(name: 'shared' | 'output' | 'temporary', available: number | null, demands: readonly PeakDemand[]) {
  const needed = peak(demands);
  const shortfall = needed === null || available === null ? null : Math.max(0, needed - available);
  return { name, available, needed, shortfall };
}

/** Only a fresh free-space reading can reflect a release. Trash and proposed savings never increase it. */
export function assessCapacity(snapshot: SystemCareSnapshot, demands: readonly PeakDemand[], now: number) {
  const expired = stale(snapshot, now);
  const valid = (value: number | null) =>
    !expired && value !== null && Number.isSafeInteger(value) && value >= 0 ? value : null;
  const output = valid(snapshot.folder?.free ?? null);
  const temporary = valid(snapshot.scratchMissing ? null : snapshot.scratchFree);
  const same = snapshot.folder?.samePool;
  const shared = pool('shared', output !== null && temporary !== null ? Math.min(output, temporary) : null, demands);
  const distinct = (['output', 'temporary'] as const).flatMap((name) => {
    const needed = demands.filter((d) => d.pool === name && d.bytes !== 0);
    return needed.length ? [pool(name, name === 'output' ? output : temporary, needed)] : [];
  });
  const both = distinct.length > 1;
  const pools = same && both ? [shared] : distinct;
  const uncertain = both && same == null;
  const incomplete = uncertain || !pools.length || pools.some((p) => p.shortfall === null) || shared.needed === null;
  const deficit = Math.max(0, ...pools.map((p) => p.shortfall ?? 0));
  return {
    pools,
    shortfall: shared.needed === null ? null : deficit || (incomplete ? null : 0),
    uncertain,
    ifShared: uncertain ? shared.shortfall : null,
    expired,
    incomplete,
  };
}

type ClockWindow = { start: number; end: number };
type Trigger = { kind: 'weekly' | 'before-job' | 'device'; at: number; offsetMinutes?: number };
type Outcome = 'running' | 'interrupted' | 'skipped' | 'confirmed';
interface Review {
  now: number;
  triggers: readonly Trigger[];
  recording?: boolean;
  paused?: boolean;
  protectedWork?: boolean;
  deviceMissing?: boolean;
  access?: 'denied' | 'unsupported' | 'unknown';
  quiet?: ClockWindow;
  window?: ClockWindow;
  expectedMinutes?: number;
  previous?: { at: number; state: Outcome; observationLost?: boolean };
}

const day = 24 * 60;

function contains(window: ClockWindow, minute: number) {
  return window.start <= window.end
    ? minute >= window.start && minute < window.end
    : minute >= window.start || minute < window.end;
}

/** A weekly occurrence belongs to its local date and minute even if the clock repeats that hour. */
function localMinute(at: number, offset = new Date(at).getTimezoneOffset()) {
  return Math.floor(at / 60_000) - offset;
}

/** All triggers here refer to the same read-only review and scope. No timers or job commands. */
export function previewReview(review: Review) {
  const { now, triggers, window, quiet, previous } = review;
  const slots = new Map<string, Trigger>();
  for (const trigger of triggers) {
    if (trigger.at > now) continue;
    const key = trigger.kind === 'weekly' ? 'weekly-' + localMinute(trigger.at, trigger.offsetMinutes) : trigger.kind;
    if (trigger.at < (slots.get(key)?.at ?? Infinity)) slots.set(key, trigger);
  }
  const due = [...slots.values()].filter((t) => !previous || t.at > previous.at);
  const missed = due.filter((t) => t.kind === 'weekly' && now - t.at >= 60_000).length;
  const allowed = (minute: number) => (!window || contains(window, minute)) && (!quiet || !contains(quiet, minute));
  const minute = ((localMinute(now) % day) + day) % day;
  let wait = 0;
  while (wait < day && !allowed((minute + wait) % day)) wait++;
  let duration = 0;
  while (duration < day && allowed((minute + wait + duration) % day)) duration++;
  const durationWarning = !!review.expectedMinutes && duration > 0 && duration < day && review.expectedMinutes > duration;
  const result = (state: Outcome | 'pending' | 'due' | 'deferred' | 'eligible', reason = '') => ({
    state,
    reason,
    missed,
    durationWarning,
    triggers: due.length,
    nextMinute: wait === day ? null : (minute + wait) % day,
  });
  if (previous?.state === 'running') return result(previous.observationLost ? 'interrupted' : 'running');
  if (previous?.state === 'interrupted') return result('interrupted', 'Check the outcome before trying again.');
  if (wait === day) return result('deferred', 'No review time is available. Change the fixed hours.');
  if (!due.length) return result(previous?.state ?? 'pending');
  if (review.recording) return result('deferred', 'A recording is in progress. Check again after saving it.');
  if (review.paused) return result('deferred', 'Work is paused. Your pause stays in place.');
  if (review.protectedWork) return result('deferred', 'Save unfinished work and check again when the queue is clear.');
  if (review.deviceMissing) return result('deferred', 'Waiting for the chosen drive. Its return time is unknown.');
  if (review.access === 'denied') return result('deferred', 'Access denied. Choose an accessible folder.');
  if (review.access === 'unsupported') return result('deferred', 'This check is unsupported on this system.');
  if (review.access === 'unknown') return result('due', 'Refresh to check access and current work.');
  if (wait) return result('deferred', quiet && contains(quiet, minute) ? 'Quiet hours are in effect.' : 'Outside review hours.');
  return result('eligible');
}

export function plan(output: number, temporary: number, other: number, overlaps: boolean): PeakDemand[] {
  const allocations: PeakDemand[] = [
    { id: 'output', pool: 'output', bytes: output, start: 0, end: 1 },
    { id: 'temporary', pool: 'temporary', bytes: temporary, start: 0, end: 1 },
  ];
  // A later job needs a new measurement with the first output still present.
  if (other > 0 && overlaps) allocations.push({ id: 'other', pool: 'output', bytes: other, start: 0, end: 1 });
  return allocations;
}

export function previewWeek(now: number, first: number | null, quiet?: ClockWindow, fixed = false) {
  const triggers: Trigger[] = [{ kind: 'before-job', at: now }];
  const next = new Date(first ?? now);
  const start = next.getHours() * 60 + next.getMinutes();
  // A preview covers at most one year. Advance by local calendar weeks across clock changes.
  if (first !== null) {
    for (let week = 0; week < 53 && next.getTime() <= now; week++) {
      triggers.push({ kind: 'weekly', at: next.getTime() });
      next.setDate(next.getDate() + 7);
    }
  }
  const window = fixed ? { start, end: (start + 60) % day } : undefined;
  return { triggers, quiet, window, next: first === null || next.getTime() <= now ? null : next };
}
