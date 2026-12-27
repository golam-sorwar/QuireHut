import { onBeforeUnmount, watch, type ComputedRef } from 'vue';
import type { CareActivity } from '@/bindings/CareActivity';
import { call } from '@/lib/bridge';
import { groupedActivity, type SpeedReading } from './accuracy';

// Only count measured CPU intervals. Time while the app was hidden, an OS
// sleep, a counter reset or a slow/unavailable read must break the run.
export function speedWindow() {
  const recent: CareActivity[] = [];
  return (next: CareActivity): SpeedReading => {
    const prior = recent.at(-1);
    const gap = prior ? next.observedAt - next.elapsedMs - prior.observedAt : 0;
    if (gap < -100 || gap > 600) recent.length = 0;
    if (
      next.elapsedMs < 1900 ||
      next.elapsedMs >= 3000 ||
      next.totalCpuPercent == null ||
      !Number.isFinite(next.totalCpuPercent) ||
      next.totalCpuPercent < 0 ||
      next.totalCpuPercent > 100
    ) {
      recent.length = 0;
      return { ...next, watchMs: 0 };
    }
    recent.push(next);
    let elapsed = recent.reduce((n, s) => n + s.elapsedMs, 0);
    while (recent.length > 1 && elapsed - recent[0]!.elapsedMs >= 10_000) elapsed -= recent.shift()!.elapsedMs;
    const watchMs = Math.min(10_000, elapsed);
    if (watchMs < 10_000) return { ...next, watchMs };
    const sustainedBusy = recent.every((s) => s.totalCpuPercent! > 80);
    let candidates: Map<string, number> | undefined;
    for (const reading of recent) {
      const high = new Map<string, number>();
      for (const row of groupedActivity(reading)) {
        if (row.cpuPercent !== null && row.cpuPercent > 25 && (!candidates || candidates.has(row.name)))
          high.set(row.name, row.cpuPercent);
      }
      candidates = high;
    }
    const heavyApp = candidates && [...candidates.entries()].sort((a, b) => b[1] - a[1])[0]?.[0];
    return { ...next, watchMs, sustainedBusy, heavyApp };
  };
}

export function useSpeedWindow(active: ComputedRef<boolean>, sample: (reading: CareActivity) => void) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let revision = 0;
  let pending = false;
  let disposed = false;
  let record = speedWindow();
  function stop() {
    revision++;
    clearTimeout(timer);
    record = speedWindow();
  }
  function visible() {
    return !disposed && active.value && !document.hidden;
  }
  async function check() {
    if (!visible() || pending) return;
    const id = revision;
    const start = Date.now();
    pending = true;
    let reading: CareActivity | undefined;
    try {
      reading = await call('careSpeed');
    } catch {
      // Clear any old verdict and resume with a fresh window.
    } finally {
      pending = false;
    }
    if (!visible()) return;
    if (id !== revision) {
      timer = setTimeout(() => void check(), 100);
      return;
    }
    const now = Date.now();
    if (reading && reading.observedAt >= start && reading.observedAt <= now && now - start < 4000) sample(record(reading));
    else {
      record = speedWindow();
      sample({ observedAt: now, elapsedMs: 0, partial: true, entries: [] });
    }
    if (visible() && id === revision) timer = setTimeout(() => void check(), Math.max(60, 2000 - (now - start)));
  }
  function visibility() {
    stop();
    if (visible()) void check();
  }
  document.addEventListener('visibilitychange', visibility);
  watch(active, visibility, { immediate: true, flush: 'sync' });
  onBeforeUnmount(() => {
    disposed = true;
    stop();
    document.removeEventListener('visibilitychange', visibility);
  });
}
