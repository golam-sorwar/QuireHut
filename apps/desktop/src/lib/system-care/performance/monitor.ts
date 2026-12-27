import type { CareVitals } from '@/bindings/CareVitals';
import type { Resource } from '@/bindings/Resource';
import { plural } from '@/lib/format';
import { memoryLabel } from './model';

export const sampleLimit = 30;
export const sampleInterval = 2_000;

export interface Sample {
  vitals: CareVitals;
  waiting: number | null;
  speed: Resource;
}

/** Never bridge a missing reading, a counter reset or a wrap. */
export function cpuPercent(before: CareVitals['cpuTicks'] | undefined, after: CareVitals['cpuTicks']) {
  if (!before || !after || ![...before, ...after].every((n) => Number.isSafeInteger(n) && n >= 0)) return null;
  const busy = after[0] - before[0];
  const total = after[1] - before[1];
  if (before[0] > before[1] || after[0] > after[1] || total <= 0 || busy < 0 || busy > total) return null;
  return Math.round((100 * busy) / total);
}

/** A run of full readings is evidence of a constraint, never proof that a process caused a slowdown. */
export function finding(samples: readonly Sample[]) {
  const latest = samples.at(-1);
  if (!latest) return '';
  const { vitals, waiting, speed } = latest;
  if (vitals.scratchMissing || vitals.scratchFree === 0) return 'Temporary storage is missing or full. Check Settings.';
  if (waiting && vitals.running >= vitals.taskLimit) {
    const recent = samples.slice(-3);
    const sustained =
      recent.length === 3 &&
      recent.every((s) => s.speed === speed && s.waiting && s.vitals.running >= s.vitals.taskLimit) &&
      vitals.observedAt - recent[0]!.vitals.observedAt <= 3 * sampleInterval;
    return sustained
      ? 'Files waited at the worker limit for three readings. Review job speed.'
      : 'All workers are busy. Another reading can show whether this lasts.';
  }
  if (waiting && vitals.running && vitals.reservedMemoryMiB >= vitals.memoryLimitMiB)
    return 'Estimated reservations reached the memory budget. New files may wait.';
  if (waiting && vitals.running && vitals.encoderSlots >= vitals.encoderLimit)
    return 'All encoder slots are reserved. Other encoding work may wait.';
  if (vitals.onBattery && speed === 'auto')
    return vitals.platform === 'macos'
      ? 'On battery. Choose Quiet to start one file at a time.'
      : 'Automatic starts one file at a time on battery.';
  if (vitals.running > 1) return 'Several workers are active. Quiet limits new starts and can take longer.';
  if (waiting === null) return 'Partial queue. See Batch for the full list.';
  return 'No clear queue constraint in this reading.';
}

export function comparison(before: Sample, after: Sample) {
  const a = before.vitals;
  const b = after.vitals;
  const delta = b.running - a.running;
  const workers = delta ? plural(Math.abs(delta), 'worker') + (delta > 0 ? ' added' : ' fewer') : 'Same worker count';
  const memory =
    a.freeMemoryMiB === null || b.freeMemoryMiB === null
      ? 'Memory change unavailable'
      : memoryLabel(b.platform) +
        ' ' +
        (b.freeMemoryMiB - a.freeMemoryMiB).toLocaleString(undefined, { signDisplay: 'exceptZero' }) +
        ' MiB';
  return workers + ' · ' + memory + (before.speed !== after.speed ? ' · Speed setting changed' : '');
}
