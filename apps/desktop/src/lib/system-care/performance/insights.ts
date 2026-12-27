import type { CareActivity } from '@/bindings/CareActivity';
import { cpuPercent, sampleInterval, type Sample } from './monitor';
import { speedVerdict } from './accuracy';

export type Metric = 'cpuPercent' | 'memoryBytes' | 'instances';

/** Process names group observations. They cannot establish an installation identity. */
export function rankActivity(current: CareActivity, prior: CareActivity | undefined, metric: Metric, query: string) {
  const match = query.trim().toLocaleLowerCase();
  const earlier = new Map(prior?.entries.map((entry) => [entry.name, entry]));
  const rows = current.entries
    .filter((entry) => entry.name.toLocaleLowerCase().includes(match))
    .sort((a, b) => (b[metric] ?? -1) - (a[metric] ?? -1) || a.name.localeCompare(b.name));
  const maximum = metric === 'cpuPercent' ? 100 : Math.max(1, rows[0]?.[metric] ?? 0);
  return rows.map((entry) => {
    const value = entry[metric];
    const previous = earlier.get(entry.name)?.[metric];
    return { entry, value, previous, width: value === null ? null : (value * 100) / maximum };
  });
}

function windowStats(samples: readonly Sample[]) {
  const first = samples[0]!.vitals;
  const last = samples.at(-1)!.vitals;
  const intervals = samples.slice(1);
  const contiguous = intervals.every((sample, i) => {
    const dt = sample.vitals.observedAt - samples[i]!.vitals.observedAt;
    return dt > 0 && dt < 2 * sampleInterval;
  });
  const comparable =
    contiguous && intervals.every((sample, i) => cpuPercent(samples[i]!.vitals.cpuTicks, sample.vitals.cpuTicks) !== null);
  const mean = (values: (number | null)[]) =>
    !contiguous || values.some((v) => v === null)
      ? null
      : Math.round(values.reduce<number>((sum, v) => sum + (v ?? 0), 0) / values.length);
  return {
    cpu: comparable ? cpuPercent(first.cpuTicks, last.cpuTicks) : null,
    memory: mean(intervals.map((s) => s.vitals.freeMemoryMiB)),
    waiting: mean(intervals.map((s) => s.waiting)),
    running: mean(intervals.map((s) => s.vitals.running)),
    seconds: contiguous ? Math.round((last.observedAt - first.observedAt) / 1000) : null,
  };
}

/** Compare equal counts of whole intervals on either side of the mark. */
export function slowdown(samples: readonly Sample[], mark: number) {
  const count = Math.min(mark, samples.length - 1 - mark, 5);
  if (!Number.isInteger(count) || count < 1) return null;
  const span = samples.slice(mark - count, mark + count + 1);
  const anchor = span[0]!;
  return {
    count,
    before: windowStats(span.slice(0, count + 1)),
    after: windowStats(span.slice(count)),
    changed: span.some((s) => s.speed !== anchor.speed || s.vitals.onBattery !== anchor.vitals.onBattery),
  };
}

/** Identical interval counts keep a longer run from dominating a comparison. */
export function compareChecks(kept: readonly Sample[], current: readonly Sample[]) {
  const size = Math.min(kept.length, current.length);
  if (size < 2 || kept === current) return null;
  const before = kept.slice(0, size);
  const after = current.slice(0, size);
  const anchor = before[0]!;
  return {
    count: size - 1,
    before: windowStats(before),
    after: windowStats(after),
    changed: [...before, ...after].some((s) => s.speed !== anchor.speed || s.vitals.onBattery !== anchor.vitals.onBattery),
  };
}
export function suggestion(samples: readonly Sample[]) {
  const latest = samples.at(-1);
  if (!latest) return;
  const { vitals: v, speed } = latest;
  if (v.scratchMissing || v.scratchFree === 0)
    return {
      task: 'maintenance',
      title: 'Review free space',
      hint: 'Check the drive used for temporary work before starting another job.',
      icon: 'folder',
    } as const;
  const recent = samples.slice(-6);
  const sustained =
    recent.length === 6 &&
    v.observedAt - recent[0]!.vitals.observedAt >= 10_000 &&
    recent.slice(1).every((s, i) => {
      const previous = recent[i]!.vitals;
      const dt = s.vitals.observedAt - previous.observedAt;
      return dt > 0 && dt < 2 * sampleInterval && (cpuPercent(previous.cpuTicks, s.vitals.cpuTicks) ?? 0) > 80;
    });
  if (sustained)
    return {
      task: 'processes',
      title: 'See running apps',
      hint: 'Processor use stayed above 80% for ten seconds. Check which apps are busy now.',
      icon: 'apps',
    } as const;
  if ((v.running > 1 || v.onBattery) && speed !== 'eco' && (speed !== 'auto' || v.platform === 'macos' || !v.onBattery))
    return {
      task: 'speed',
      title: 'Review job speed',
      hint: 'Quiet starts one file at a time. Your batch may take longer.',
      icon: 'sliders',
    } as const;
  if (v.running === 0 && v.activeCount === 0 && v.freeMemoryMiB !== null && v.freeMemoryMiB < 512)
    return {
      task: 'previews',
      title: 'Review idle previews',
      hint: 'Less than 512 MiB available in the last reading. Idle previews can be loaded again.',
      icon: 'image',
    } as const;
}

/** Parent names come from a stable OS parent in both observations. Leave child metrics separate. */
export function family(activity: CareActivity, name: string) {
  const match = activity.entries.find((item) => item.name === name);
  if (!match) return [];
  const parent = activity.entries.find((item) => item.name === match.parent);
  const root = parent ?? match;
  return [root, ...activity.entries.filter((item) => item.name !== root.name && item.parent === root.name)];
}

export function activitySummary(activity: CareActivity) {
  if (activity.totalCpuPercent != null) return speedVerdict(activity).detail;
  const dominant = activity.entries.filter((e) => e.cpuPercent !== null && e.cpuPercent > 50);
  if (dominant.length === 1) return dominant[0]!.name + ' used more than half of the processor in this brief check.';
  if (activity.thermalPressure === 'Critical' || activity.thermalPressure === 'High')
    return 'Your Mac reported ' + activity.thermalPressure.toLowerCase() + ' thermal pressure. Consider reducing new work.';
  if ((activity.ioStallPercent ?? 0) > 0) return 'Some programs waited for input or output during the last ten seconds.';
  if ((activity.memoryStallPercent ?? 0) > 0) return 'Some programs waited for memory during the last ten seconds.';
  if (!activity.entries.some((e) => e.cpuPercent !== null)) return 'There was no reliable processor reading. Check again.';
  return 'These readings do not explain a slowdown.';
}

export function explainComparison(result: NonNullable<ReturnType<typeof slowdown>>) {
  const { before, after } = result;
  if (before.seconds === null || after.seconds === null) return 'A gap in the readings prevents a comparison.';
  const reasons = [];
  if (before.cpu !== null && after.cpu !== null && Math.abs(after.cpu - before.cpu) >= 10)
    reasons.push(
      'CPU use ' + (after.cpu > before.cpu ? 'rose' : 'fell') + ' by ' + Math.abs(after.cpu - before.cpu) + ' percentage points.',
    );
  if (before.memory !== null && after.memory !== null && Math.abs(after.memory - before.memory) >= 256)
    reasons.push(
      'Available memory ' +
        (after.memory > before.memory ? 'rose' : 'fell') +
        ' by ' +
        Math.abs(after.memory - before.memory).toLocaleString() +
        ' MiB.',
    );
  if (before.waiting !== null && after.waiting !== null && before.waiting !== after.waiting)
    reasons.push(
      after.waiting > before.waiting ? 'More files were waiting in QuireHut.' : 'Fewer files were waiting in QuireHut.',
    );
  return reasons.slice(0, 2).join(' ') || 'These readings do not explain a slowdown.';
}

export function timelineValues(samples: readonly Sample[]) {
  return {
    cpu: samples.map((s, i) => cpuPercent(samples[i - 1]?.vitals.cpuTicks, s.vitals.cpuTicks)),
    memory: samples.map(({ vitals }) => vitals.freeMemoryMiB),
    storage: samples.map(({ vitals }) => (vitals.scratchMissing ? null : vitals.scratchFree)),
    power: samples.map(({ vitals }) => (vitals.onBattery === null ? null : vitals.onBattery ? 1 : 2)),
    waiting: samples.map((s) => s.waiting),
  };
}
