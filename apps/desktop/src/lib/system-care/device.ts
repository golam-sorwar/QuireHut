import { computed, onBeforeUnmount, shallowRef, toRaw, watch } from 'vue';
import type { CareDevice } from '@/bindings/CareDevice';
import type { CareVitals } from '@/bindings/CareVitals';
import { call } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import type { SystemCareSnapshot } from './contract';
import { freshness, stale } from './maintenance/model';
import { cpuPercent } from './performance/monitor';

export const unavailable = 'Unavailable';

// Presence comes from the internal pack, never from a UPS or the current
// power source alone. Older brokers supplied only a charge percentage.
export function batteryFacts(device: CareDevice | null) {
  function valid(n: number | undefined, low: number, high: number) {
    return n != null && Number.isInteger(n) && n >= low && n <= high ? n : null;
  }
  const percent = valid(device?.batteryPercent, 0, 100);
  if (!device || !(device.batteryPresent ?? percent !== null)) return null;
  const reported = device.batteryCondition;
  const condition =
    reported &&
    [
      'Good',
      'Fair',
      'Poor',
      'Normal',
      'Check Battery',
      'Permanent Battery Failure',
      'Service Recommended',
      'Overheating',
      'Dead',
      'Over voltage',
      'Failure',
      'Cold',
      'Warm',
      'Hot',
      'Calibration required',
    ].includes(reported)
      ? reported
      : null;
  return {
    percent,
    condition,
    cycles: valid(device.batteryCycles, device.platform === 'windows' ? 1 : 0, 99_999),
    capacity: valid(device.batteryCapacityPercent, 1, 150),
  };
}

interface Observation {
  device: CareDevice | null;
  sample: CareVitals | null;
  cpu: number | null;
  loading: boolean;
}

const empty: Observation = { device: null, sample: null, cpu: null, loading: false };

function fresh(at: number, now = Date.now()) {
  return Number.isFinite(at) && at <= now && now - at < freshness;
}

// The dashboard and device dialog may be visible together. Share one pair of counters
// for this exact review, without retaining its folder grant or keeping a poller alive.
function createSession() {
  const reading = shallowRef<Observation>(empty);
  let generation = 0;
  let clients = 0;
  let second: ReturnType<typeof setTimeout> | undefined;
  let expiry: ReturnType<typeof setTimeout> | undefined;
  let started = 0;

  function stop() {
    generation++;
    clearTimeout(second);
    clearTimeout(expiry);
    // An interrupted pair has no valid CPU result. Start over only when visible again.
    if (reading.value.loading) reading.value = empty;
  }

  function expire() {
    stop();
    reading.value = empty;
  }

  function age() {
    const now = Date.now();
    if (!fresh(started, now)) expire();
    else expiry = setTimeout(expire, started + freshness - now);
  }

  async function measure() {
    stop();
    const id = generation;
    started = Date.now();
    reading.value = { ...empty, loading: true };
    age();
    const [device, first] = await Promise.allSettled([call('careDevice'), call('careVitals')]);
    if (id !== generation) return;
    const sample =
      first.status === 'fulfilled' && first.value && first.value.observedAt >= started && fresh(first.value.observedAt)
        ? first.value
        : null;
    reading.value = {
      device: device.status === 'fulfilled' ? (device.value ?? null) : null,
      sample,
      cpu: null,
      loading: !!sample?.cpuTicks,
    };
    if (!sample?.cpuTicks) return;
    second = setTimeout(async () => {
      if (id !== generation || document.hidden) return;
      if (!fresh(started)) return expire();
      let next: CareVitals | null;
      try {
        next = await call('careVitals');
      } catch {
        next = null;
      }
      if (id !== generation) return;
      const elapsed = next ? next.observedAt - sample.observedAt : 0;
      const valid = !!next && elapsed > 0 && elapsed < 10000 && fresh(next.observedAt);
      reading.value = {
        ...reading.value,
        sample: valid ? next : sample,
        cpu: valid && next ? cpuPercent(sample.cpuTicks, next.cpuTicks) : null,
        loading: false,
      };
    }, 1000);
  }

  function subscribe() {
    if (++clients === 1 && reading.value !== empty) age();
    if (reading.value === empty) void measure();
    return () => {
      if (--clients === 0) stop();
    };
  }
  return { reading, measure, subscribe };
}

type Session = ReturnType<typeof createSession>;
const sessions = new WeakMap<SystemCareSnapshot, Session>();

export function useDeviceReadings(scope: () => SystemCareSnapshot | null, active: () => boolean, mode: 'overview' | 'dialog') {
  const shown = shallowRef(!document.hidden);
  function visibility() {
    shown.value = !document.hidden;
  }
  document.addEventListener('visibilitychange', visibility);
  onBeforeUnmount(() => document.removeEventListener('visibilitychange', visibility));
  const session = shallowRef<Session | null>(null);
  const current = shallowRef<SystemCareSnapshot | null>(null);
  watch(
    [scope, () => active() && shown.value],
    ([snapshot, visible], _, cleanup) => {
      current.value = null;
      session.value = null;
      if (!visible) return;
      const now = Date.now();
      if (snapshot && !stale(snapshot, now)) current.value = snapshot;
      if (mode === 'overview' && !current.value) return;
      const shared = (snapshot && sessions.get(toRaw(snapshot))) || createSession();
      if (snapshot) sessions.set(toRaw(snapshot), shared);
      session.value = shared;
      const release = shared.subscribe();
      function disconnect() {
        if (session.value === shared) {
          session.value = null;
          release();
        }
      }
      let timer: ReturnType<typeof setTimeout> | undefined;
      if (current.value)
        timer = setTimeout(
          () => {
            current.value = null;
            if (mode === 'overview') disconnect();
          },
          current.value.observedAt + freshness - now,
        );
      cleanup(() => {
        clearTimeout(timer);
        disconnect();
      });
    },
    { immediate: true, flush: 'sync' },
  );

  const reading = computed(() => session.value?.reading.value ?? empty);
  const details = computed(() => reading.value.device);
  const sample = computed(() => reading.value.sample);
  const loading = computed(() => reading.value.loading);
  const meters = computed(() => {
    const { device, cpu, sample, loading } = reading.value;
    const v = sample ?? current.value;
    const memoryTotal = device?.totalMemoryMiB;
    const diskTotal = current.value?.scratchMissing ? null : current.value?.scratchCapacity;
    const power = v?.onBattery;
    const pack = batteryFacts(device);
    const percent = pack?.percent ?? null;
    const source = power == null ? '' : power ? (pack ? 'Battery' : '') : 'External power';
    const estimated = v?.platform === 'macos';
    return {
      cpu: {
        label: 'CPU load',
        icon: 'sliders',
        value: cpu === null ? (loading ? 'Measuring…' : unavailable) : cpu + '%',
        ratio: cpu,
        total: null,
      },
      memory: {
        estimated,
        label: estimated ? 'Estimated available memory' : 'Available memory',
        icon: 'layers',
        ...capacity(v?.freeMemoryMiB, memoryTotal, memory),
      },
      disk: {
        label: 'Temporary drive free',
        icon: 'folder',
        ...capacity(v?.scratchMissing ? null : v?.scratchFree, diskTotal, bytes),
      },
      power: {
        label: 'Power',
        icon: 'play',
        value: percent === null ? source || unavailable : (source || 'Battery') + ' · ' + percent + '%',
        ratio: percent,
        total: null,
      },
    } as const;
  });
  return { details, sample, loading, meters, refresh: () => session.value?.measure() };
}

function capacity(value: number | null | undefined, total: number | null | undefined, format: (value: number) => string) {
  if (value == null || !Number.isFinite(value) || value < 0) return { value: unavailable, total: null, ratio: null };
  const known = total != null && Number.isFinite(total) && total > 0 && value <= total;
  return { value: format(value), total: known ? format(total) : null, ratio: known ? (100 * value) / total : null };
}

export function uptime(seconds?: number | null) {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return unavailable;
  const days = Math.floor(seconds / 86400);
  const hours = Math.floor((seconds % 86400) / 3600);
  return seconds < 60
    ? 'Under a minute'
    : (days ? days + 'd ' : '') + (hours || days ? hours + 'h ' : '') + Math.floor((seconds % 3600) / 60) + 'm';
}

export function memory(n: number) {
  return n < 1024 ? n.toLocaleString() + ' MiB' : (n / 1024).toLocaleString(undefined, { maximumFractionDigits: 1 }) + ' GiB';
}
