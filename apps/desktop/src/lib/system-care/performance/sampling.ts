import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { CareVitals } from '@/bindings/CareVitals';
import { call } from '@/lib/bridge';
import type { SystemCareContext } from '../contract';

/** Only the visible panel can schedule readings. The broker never receives the selected folder. */
export function useVitals(
  context: () => SystemCareContext,
  receive: (result: CareVitals | null, due: number, now: number) => number | 'deferred' | null,
  defer?: (due: number, now: number) => boolean,
) {
  const due = ref<number | null>(null);
  const reading = ref(false);
  const shown = ref(!document.hidden);
  const allowed = computed(() => shown.value && context().visible && !context().busy);
  const canStart = computed(() => allowed.value && !reading.value && due.value === null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let revision = 0;

  function stop() {
    clearTimeout(timer);
    due.value = null;
    revision++;
  }

  function schedule(at: number) {
    due.value = at;
    // Recheck long waits against the clock after sleep or a time change.
    const wait = Math.min(60_000, at - Date.now());
    if (wait > 0) timer = setTimeout(() => schedule(at), wait);
    else void sample(at);
  }

  async function sample(at: number) {
    if (!allowed.value) return stop();
    if (defer?.(at, Date.now())) {
      timer = setTimeout(() => schedule(at), 60_000);
      return;
    }
    const current = revision;
    const started = Date.now();
    reading.value = true;
    let value: CareVitals | null;
    try {
      value = await call('careVitals');
    } catch {
      value = null;
    }
    reading.value = false;
    if (current !== revision || !allowed.value) return;
    const now = Date.now();
    const fresh = value && value.observedAt >= started && value.observedAt <= now && now - started < 60_000;
    const next = receive(fresh ? value : null, at, now);
    if (next === 'deferred') timer = setTimeout(() => schedule(at), 60_000);
    else if (next === null || !Number.isFinite(next) || next <= now) stop();
    else schedule(next);
  }

  function start(at = Date.now()) {
    if (canStart.value && Number.isFinite(at)) schedule(at);
  }

  function visibility() {
    shown.value = !document.hidden;
  }
  document.addEventListener('visibilitychange', visibility);
  watch([allowed, () => context().revision, () => context().tabId], stop, { flush: 'sync' });
  onBeforeUnmount(() => {
    document.removeEventListener('visibilitychange', visibility);
    stop();
  });
  return { due, reading, canStart, start, stop };
}
