import type { CareMonitorReading } from '@/bindings/CareMonitorReading';
import type { CareMonitorSettings } from '@/bindings/CareMonitorSettings';
import { byteUnits } from '@/lib/format';

export type Signal = 'space' | 'cpu';
export function explainMissing(reason: string, signal: Signal) {
  switch (reason) {
    case 'work':
      return 'Waiting for active jobs';
    case 'quiet':
      return 'Paused for quiet hours';
    case 'power':
      return 'Waiting for external power';
    default:
      return signal === 'cpu' ? 'CPU needs two valid readings' : 'No space reading';
  }
}

/** Replay thresholds only against observed values, preserving the original cadence and all gaps. */
export function historySeries(history: readonly CareMonitorReading[], signal: Signal, settings: CareMonitorSettings) {
  const limit = signal === 'space' ? settings.minimumGiB * byteUnits.GiB : settings.cpuPercent;
  const ordered = [...history].reverse();
  let episodes = 0,
    streak = 0,
    longest = 0;
  let gapCount = 0,
    skipped = 0,
    measured = 0,
    crossed = 0;
  const points = ordered.map((entry, i) => {
    const previous = ordered[i - 1];
    const gap = !!previous && (entry.at <= previous.at || entry.at - previous.at > settings.intervalMinutes * 120000);
    if (gap) {
      gapCount++;
      streak = 0;
    }
    const value = entry.reason !== 'checked' || !limit ? null : signal === 'space' ? entry.free : entry.cpu;
    const beyond = value !== null && (signal === 'space' ? value < limit : value >= limit);
    if (entry.reason !== 'checked') skipped++;
    if (value !== null) measured++;
    if (beyond) {
      if (!streak) episodes++;
      crossed++;
      streak++;
      longest = Math.max(longest, streak);
    } else streak = 0;
    return { entry, value, gap, beyond };
  });
  const scale = signal === 'space' ? Math.max(1, limit, ...points.map((p) => p.value ?? 0)) : 100;
  const last = points.at(-1);
  const recent = points.slice(-3);
  const repeated =
    last &&
    last.entry.reason !== 'checked' &&
    recent.length === 3 &&
    recent.every((p, i) => (!i || !p.gap) && p.entry.reason === last.entry.reason)
      ? last.entry.reason
      : null;
  return { limit, points, scale, gapCount, skipped, measured, crossed, episodes, longest, repeated };
}

export function previewThresholds(
  history: readonly CareMonitorReading[],
  current: CareMonitorSettings,
  draft: CareMonitorSettings,
) {
  const summaries = [];
  for (const signal of ['space', 'cpu'] as const) {
    const val = signal === 'space' ? 'minimumGiB' : 'cpuPercent';
    if (!current[val] || !draft[val] || current[val] === draft[val]) continue;
    const series = historySeries(history, signal, { ...current, [val]: draft[val] });
    if (series.measured)
      summaries.push({ label: signal === 'space' ? 'Low space' : 'High CPU', hits: series.crossed, total: series.measured });
  }
  return summaries;
}
