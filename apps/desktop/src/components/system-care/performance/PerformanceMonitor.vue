<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { bytes } from '@/lib/format';
import { settings } from '@/lib/store';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { memoryLabel, speeds } from '@/lib/system-care/performance/model';
import { comparison, finding, sampleInterval, sampleLimit, type Sample } from '@/lib/system-care/performance/monitor';
import { compareChecks, explainComparison, slowdown, suggestion, timelineValues } from '@/lib/system-care/performance/insights';
import { recentMoments } from '@/lib/system-care/performance/moments';
import { background } from '@/lib/system-care/maintenance/background';
import CareIcon from '../CareIcon.vue';
import { useVitals } from '@/lib/system-care/performance/sampling';

const props = defineProps<{ context: SystemCareContext; waiting: number | null; moments?: boolean }>();
const emit = defineEmits<{ review: [task: NonNullable<ReturnType<typeof suggestion>>['task']] }>();
const samples = shallowRef<Sample[]>([]);
const marked = ref<number>();
const kept = shallowRef<Sample[]>();
const cursor = ref<number>();
const failed = ref(false);
const { due, canStart, start, stop } = useVitals(
  () => props.context,
  (vitals, _at, now) => {
    const last = samples.value.at(-1);
    if (
      !vitals ||
      (last && (last.vitals.observedAt >= vitals.observedAt || last.vitals.observedAt <= vitals.observedAt - sampleInterval * 5))
    ) {
      failed.value = true;
      return null;
    }
    samples.value = [...samples.value, { vitals, waiting: props.waiting, speed: settings.resource }];
    return samples.value.length < sampleLimit ? now + sampleInterval : null;
  },
);
const current = computed(() => samples.value[cursor.value ?? samples.value.length - 1]);
const reference = computed(() => samples.value[marked.value ?? 0]);
const latest = computed(() => samples.value.at(-1));
const advice = computed(() => finding(samples.value));
const action = computed(() => suggestion(samples.value));
const position = computed(() => cursor.value ?? samples.value.length - 1);
const metrics = [
  { id: 'cpu', name: 'CPU', icon: 'desktop' },
  { id: 'memory', name: 'Available RAM', icon: 'layers' },
  { id: 'storage', name: 'Free space', icon: 'folder' },
  { id: 'power', name: 'Power', icon: 'sliders' },
  { id: 'waiting', name: 'Waiting', icon: 'batch' },
] as const;
type Signal = (typeof metrics)[number]['id'];
const metric = ref<Signal>('cpu');
const tracks = computed(() => {
  const values = timelineValues(samples.value);
  return metrics.map((m) => {
    const row = values[m.id];
    const scale = m.id === 'cpu' ? 100 : m.id === 'power' ? 2 : Math.max(1, ...row.map((value) => value ?? 0));
    return { ...m, values: row, scale };
  });
});
function format(n: number | null | undefined, unit = '') {
  return n == null ? '—' : n.toLocaleString() + unit;
}
function display(key: Signal, index: number, n: number | null | undefined) {
  if (key === 'cpu' && index === 0 && samples.value[0]?.vitals.cpuTicks) return 'Baseline';
  if (n == null) return 'Unavailable';
  switch (key) {
    case 'cpu':
      return format(n, '%');
    case 'memory':
      return format(n, ' MiB');
    case 'storage':
      return bytes(n);
    case 'power':
      return n === 1 ? 'Battery' : 'External';
    case 'waiting':
      return format(n);
  }
}
const metricName = computed(() => metrics.find((m) => m.id === metric.value)!.name);
const focusedValue = computed(() =>
  display(metric.value, position.value, tracks.value.find((track) => track.id === metric.value)?.values[position.value]),
);
const windows = computed(() =>
  marked.value !== undefined
    ? slowdown(samples.value, marked.value)
    : kept.value
      ? compareChecks(kept.value, samples.value)
      : null,
);
const comparisonRows = [
  { id: 'cpu', label: 'System CPU', unit: '%' },
  { id: 'memory', label: 'Available memory', unit: ' MiB' },
  { id: 'running', label: 'Workers', unit: '' },
  { id: 'waiting', label: 'Files waiting', unit: '' },
] as const;
const capacity = computed(() => Math.max(1, ...samples.value.map((s) => Math.max(s.vitals.running, s.vitals.taskLimit))));
const lines = computed(() => {
  const values = samples.value;
  const points = (field: 'running' | 'taskLimit') =>
    values.map((s, i) => [center(i), 100 - (s.vitals[field] * 100) / capacity.value].join(',')).join(' ');
  return { active: points('running'), limit: points('taskLimit') };
});
function moveReading(event: KeyboardEvent, index: number) {
  const next =
    event.key === 'Home'
      ? 0
      : event.key === 'End'
        ? samples.value.length - 1
        : event.key === 'ArrowLeft'
          ? Math.max(0, index - 1)
          : event.key === 'ArrowRight'
            ? Math.min(samples.value.length - 1, index + 1)
            : null;
  if (next === null) return;
  event.preventDefault();
  cursor.value = next;
  (event.currentTarget as HTMLElement).parentElement?.querySelectorAll('button')[next]?.focus();
}
function center(index: number) {
  return (100 * (index + 0.5)) / Math.max(1, samples.value.length);
}
function offset(index: number) {
  return center(index) + '%';
}

function clear() {
  kept.value = undefined;
  reset();
}
function reset() {
  samples.value = [];
  metric.value = 'cpu';
  marked.value = cursor.value = undefined;
  failed.value = false;
}
watch([() => props.context.tabId, () => props.context.revision], clear);
function begin() {
  if (!canStart.value) return;
  reset();
  start();
}
const monitorHistory = computed(() =>
  props.moments && props.context.visible ? recentMoments(background.value, Date.now()) : [],
);
const recentComparison = computed(() => {
  const size = samples.value.length;
  return size >= 3 ? slowdown(samples.value, size - 1 - Math.min(5, Math.floor((size - 1) / 2))) : null;
});
// A stopped check remains stopped even when the panel renders again.
watch(
  [() => props.moments, () => props.context.visible, () => props.context.busy],
  ([moments, visible, busy]) => {
    if (moments && visible && !busy && canStart.value && !samples.value.length) begin();
  },
  { immediate: true, flush: 'post' },
);
defineExpose({ begin, canStart });
</script>

<template>
  <section v-if="moments" class="care-card" data-testid="sc-last-moments">
    <div class="care-actions">
      <CareIcon class="object" name="speed" />
      <div class="grow">
        <h3>
          {{
            recentComparison
              ? explainComparison(recentComparison)
              : monitorHistory.length
                ? 'Recent background readings'
                : 'No earlier readings to explain the slowdown'
          }}
        </h3>
        <p class="hint">
          {{
            recentComparison
              ? 'Compared the latest two equal periods in this check. Changes alone cannot prove a cause.'
              : 'Leave this check open while working to see what changes.'
          }}
        </p>
      </div>
    </div>
    <details v-if="monitorHistory.length">
      <summary>Recent readings from the warning monitor</summary>
      <ul class="care-list">
        <li v-for="h in monitorHistory" :key="h.at">
          <span class="grow">{{ new Date(h.at).toLocaleTimeString() }}</span>
          <span>{{ h.cpu == null ? 'Processor unknown' : h.cpu + '% processor' }}</span>
          <span>{{ h.freeMemoryMiB == null ? 'Memory unknown' : h.freeMemoryMiB + ' MiB available' }}</span>
        </li>
      </ul>
    </details>
  </section>
  <div class="care-card">
    <div class="care-actions">
      <AppIcon name="desktop" class="accent" :size="19" />
      <h3 class="grow">{{ due === null ? 'CPU and QuireHut jobs' : 'Checking performance…' }}</h3>
      <template v-if="due === null">
        <button type="button" class="btn primary" :disabled="!canStart" data-testid="sc-performance-again" @click="begin">
          <AppIcon name="play" :size="16" />{{ samples.length ? 'Check again' : 'Start checking' }}
        </button>
        <slot />
      </template>
      <template v-else>
        <button
          type="button"
          class="btn primary"
          :disabled="!latest"
          data-testid="sc-performance-mark"
          @click="marked = samples.length - 1"
        >
          <AppIcon name="bookmark" :size="16" />It was slow just now
        </button>
        <button type="button" class="btn" data-testid="sc-performance-stop" @click="stop">
          <AppIcon name="pause" :size="16" />Stop checking
        </button>
      </template>
    </div>
    <p class="hint">
      {{
        due === null
          ? 'Check for up to one minute. Leaving this screen stops the check.'
          : 'If your computer slows down, mark the moment to compare it with later readings.'
      }}
    </p>
  </div>
  <div v-if="kept?.length" class="care-actions care-note" data-testid="sc-comparison-kept">
    <AppIcon name="compare" :size="17" />
    <span class="grow"
      >{{ speeds[kept[0]!.speed] }} · {{ new Date(kept[0]!.vitals.observedAt).toLocaleTimeString() }} ·
      {{ kept === samples ? 'Check again with similar work to compare.' : 'Earlier check kept in this tab.' }}</span
    >
    <button class="btn quiet" type="button" @click="kept = undefined">Forget check</button>
  </div>
  <p v-if="failed" class="note warn" role="status">Reading interrupted. Try again.</p>
  <section v-if="current && latest" class="care-card">
    <div class="care-actions">
      <AppIcon class="accent" name="batch" :size="18" />
      <h3 class="grow">QuireHut activity</h3>
      <span class="hint num">{{ samples.length }} / {{ sampleLimit }} readings</span>
      <span class="badge">{{ due === null ? 'Stopped' : 'Sampling' }}</span>
    </div>
    <div class="care-actions hint">
      <span class="key">Active</span><span class="key limit">Estimated limit</span>
      <span class="grow"></span>
      <span>{{ new Date(current.vitals.observedAt).toLocaleTimeString() }} · {{ speeds[current.speed] }}</span>
    </div>
    <div class="signal">
      <span class="workers"><AppIcon name="batch" :size="16" />Workers</span>
      <div class="graph" aria-hidden="true">
        <svg viewBox="0 0 100 100" preserveAspectRatio="none">
          <path d="M0 0H100 M0 50H100 M0 100H100" stroke="var(--line)" />
          <template v-if="samples.length > 1">
            <polygon
              :points="center(0) + ',100 ' + lines.active + ' ' + center(samples.length - 1) + ',100'"
              opacity=".12"
              fill="var(--action)"
            />
            <polyline :points="lines.limit" stroke="var(--muted)" stroke-dasharray="4 5" />
            <polyline :points="lines.active" stroke="var(--action)" stroke-width="2.5" />
          </template>
        </svg>
        <span v-if="marked !== undefined" class="marker" :style="{ left: offset(marked) }"></span>
        <span class="cursor" :style="{ left: offset(position) }"></span>
        <i :style="{ left: offset(position), bottom: (100 * current.vitals.running) / capacity + '%' }"></i>
      </div>
      <span class="num">{{ current.vitals.running }} / {{ current.vitals.taskLimit }}</span>
    </div>
    <div class="signals" role="group" aria-label="Activity over time">
      <div v-for="m in tracks" :key="m.id" class="signal" :data-signal="m.id">
        <button
          type="button"
          class="btn quiet"
          :aria-pressed="metric === m.id"
          :data-testid="'sc-chart-' + m.id"
          @click="metric = m.id"
        >
          <AppIcon :name="m.icon" :size="16" />{{ m.name }}
        </button>
        <div class="loads" role="group" :aria-label="m.name + ' by reading'">
          <button
            v-for="(usage, i) in m.values"
            :key="i"
            type="button"
            :aria-label="'Reading ' + (i + 1) + ' · ' + m.name + ' ' + display(m.id, i, usage)"
            :title="new Date(samples[i]!.vitals.observedAt).toLocaleTimeString() + ' · ' + display(m.id, i, usage)"
            :aria-pressed="position === i"
            :class="{ selected: position === i, missing: usage === null, flagged: i === marked }"
            :tabindex="position === i && metric === m.id ? 0 : -1"
            @keydown="moveReading($event, i)"
            @click="
              metric = m.id;
              cursor = i;
            "
          >
            <i v-if="usage !== null" :style="{ height: (usage * 100) / m.scale + '%' }" />
          </button>
        </div>
        <span class="num" :data-testid="'sc-performance-' + m.id">{{ display(m.id, position, m.values[position]) }}</span>
      </div>
    </div>
    <p class="hint">CPU starts at the second reading. Stripes show missing values. Space is free on the temporary drive.</p>
    <div v-if="samples.length > 1" class="care-actions">
      <input
        aria-label="Inspect reading"
        class="grow"
        type="range"
        min="0"
        :max="samples.length - 1"
        :value="position"
        :aria-valuetext="
          'Reading ' + (position + 1) + ', ' + current.vitals.running + ' active workers, ' + metricName + ' ' + focusedValue
        "
        @input="cursor = ($event.target as HTMLInputElement).valueAsNumber"
      />
      <button
        v-if="due === null && position > 0 && position < samples.length - 1"
        type="button"
        class="btn quiet"
        data-testid="sc-compare-here"
        @click="marked = position"
      >
        <AppIcon name="bookmark" :size="16" />Compare here
      </button>
      <button v-if="cursor !== undefined" type="button" class="btn quiet" @click="cursor = undefined">Show latest</button>
    </div>
    <div v-if="marked !== undefined || windows" class="compare">
      <div class="care-actions">
        <AppIcon class="accent" name="bookmark" :size="17" />
        <h3 class="grow">{{ marked !== undefined ? 'Around the slowdown' : 'Compare checks' }}</h3>
        <button v-if="marked !== undefined" type="button" class="btn quiet" @click="marked = undefined">Clear mark</button>
      </div>
      <template v-if="windows">
        <p data-testid="sc-comparison-explanation">{{ explainComparison(windows) }}</p>
        <div class="comparison num" :data-testid="marked !== undefined ? 'sc-slowdown' : 'sc-comparison'">
          <span class="hint">Averages</span><span class="hint">Before · {{ format(windows.before.seconds, ' s') }}</span
          ><span class="hint">After · {{ format(windows.after.seconds, ' s') }}</span>
          <template v-for="row in comparisonRows" :key="row.id">
            <span>{{ row.label }}</span>
            <span>{{ format(windows.before[row.id], row.unit) }}</span>
            <span>{{ format(windows.after[row.id], row.unit) }}</span>
          </template>
        </div>
        <p class="hint">
          {{
            marked !== undefined
              ? 'Up to five intervals on either side.'
              : 'Comparing the first ' + windows.count + (windows.count === 1 ? ' interval' : ' intervals') + ' of each check.'
          }}
          A dash means unavailable.
          {{ windows.changed ? 'The power source or speed setting changed.' : 'These readings cannot prove the cause.' }}
        </p>
      </template>
      <p v-else class="hint">
        {{
          marked === 0
            ? 'No earlier readings. Mark a later moment to compare.'
            : due === null
              ? 'No later readings.'
              : 'Waiting for another reading…'
        }}
      </p>
    </div>
    <p class="care-note" data-testid="sc-performance-finding">{{ advice }}</p>
    <div v-if="action && due === null" class="care-actions">
      <span class="hint grow">{{ action.hint }}</span>
      <button type="button" class="btn" :disabled="!context.visible || context.busy" @click="emit('review', action.task)">
        <AppIcon :name="action.icon" :size="16" />{{ action.title }}
      </button>
    </div>
    <details>
      <summary>Reading details</summary>
      <div class="stats num" data-testid="sc-performance-reading">
        <span
          ><strong>{{ current.vitals.running }} / {{ current.vitals.taskLimit }}</strong
          >Active workers</span
        >
        <span
          ><strong>{{ current.waiting ?? '—' }}</strong
          >Waiting here</span
        >
        <span
          ><strong>{{ current.vitals.encoderSlots }} / {{ current.vitals.encoderLimit }}</strong
          >Encoder slots reserved</span
        >
        <span
          ><strong>{{
            current.vitals.freeMemoryMiB === null ? '—' : current.vitals.freeMemoryMiB.toLocaleString() + ' MiB'
          }}</strong
          >{{ memoryLabel(current.vitals.platform) }}</span
        >
      </div>
    </details>
    <p v-if="reference && reference !== latest" class="num">
      {{ marked === undefined ? 'First to latest' : 'Marked reading ' + (marked + 1) + ' to latest' }} ·
      {{ comparison(reference, latest) }}
    </p>
    <p v-else-if="marked !== undefined">Reading {{ marked + 1 }} marked.</p>
    <details>
      <summary>How these readings work</summary>
      <p class="hint num">
        {{ current.vitals.reservedMemoryMiB.toLocaleString() }} / {{ current.vitals.memoryLimitMiB.toLocaleString() }} MiB
        estimated queue budget ·
        {{
          current.vitals.scratchMissing || current.vitals.scratchFree === null
            ? 'Temporary space unknown'
            : bytes(current.vitals.scratchFree) + ' free for temporary files'
        }}
      </p>
      <p class="hint">
        CPU covers the system between readings, about {{ sampleInterval / 1000 }} seconds apart. Hiding or refreshing stops
        collection. Memory, space and queue bars use the highest reading on each row. Short power bars indicate battery use. Tall
        bars indicate external power.
        <template v-if="current.vitals.platform === 'macos'">Memory includes free and inactive pages.</template>
      </p>
    </details>
    <div v-if="due === null" class="care-actions">
      <button
        v-if="samples.length >= 2 && kept !== samples"
        class="btn"
        type="button"
        data-testid="sc-keep-check"
        @click="kept = samples"
      >
        <AppIcon name="compare" :size="16" />{{ kept ? 'Replace earlier check' : 'Keep for comparison' }}
      </button>
      <button type="button" class="btn quiet" @click="clear"><AppIcon name="close" :size="16" />Clear sample</button>
    </div>
  </section>
</template>
<style scoped>
.object {
  width: 58px;
  height: 58px;
}
.accent {
  color: var(--action);
}
.graph {
  height: 60px;
  position: relative;
  margin: 8px 0;
}
.loads {
  display: flex;
  gap: 2px;
  height: 25px;
  min-width: 0;
}
.signals {
  display: grid;
  gap: 4px;
  font-size: 13px;
}
.signal {
  display: grid;
  grid-template-columns: 134px minmax(0, 1fr) 108px;
  align-items: center;
  gap: 10px;
}
.workers {
  display: flex;
  align-items: center;
  gap: 6px;
}
.signal > .btn,
.workers {
  justify-content: flex-start;
  font-size: inherit;
  padding: 4px 8px;
}
.signal > .btn[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.signal > .num {
  text-align: right;
}
@container (max-width:500px) {
  .signal {
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px;
  }
  .loads,
  .graph {
    grid-column: 1/-1;
    grid-row: 2;
  }
}
.compare {
  display: grid;
  gap: 8px;
  background: var(--canvas);
  padding: 12px;
  border-radius: var(--r);
}
.comparison {
  display: grid;
  gap: 6px;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  font-size: 13px;
  overflow-wrap: anywhere;
}
.comparison span:not(:nth-child(3n + 1)) {
  text-align: right;
}
.comparison span:nth-child(3n) {
  color: var(--action);
  font-weight: 500;
}
.loads button {
  min-width: 0;
  padding: 0;
  flex: 1;
  display: flex;
  align-items: flex-end;
  background: var(--tint);
}
.loads i {
  width: 100%;
  background: linear-gradient(to top, color-mix(in srgb, var(--ink) 44%, var(--qh-amber)), var(--qh-amber));
}
@media (forced-colors: active) {
  .loads i {
    background: ButtonText;
    forced-color-adjust: none;
  }
  .loads .missing {
    border: 1px dashed GrayText;
  }
  .loads .flagged {
    border-bottom: 3px solid Highlight;
  }
}
:root[data-theme='contrast'] .loads i {
  background: var(--ink);
}
:root[data-theme='contrast'] .loads button {
  border-bottom: 1px solid var(--ink);
}
:root[data-theme='contrast'] .signal > .btn[aria-pressed='true'] {
  box-shadow: inset 0 0 0 1px var(--ink);
}
.loads .flagged {
  box-shadow: 0 3px var(--qh-amber);
}
.loads button:hover,
.loads .selected {
  outline: 1px solid var(--ink);
}
.loads .missing {
  background: repeating-linear-gradient(120deg, var(--line) 0 2px, transparent 2px 6px);
}
.graph svg {
  width: 100%;
  height: 100%;
  overflow: visible;
}
.graph svg * {
  vector-effect: non-scaling-stroke;
}
polyline {
  fill: none;
  stroke-linejoin: round;
}
.graph i {
  position: absolute;
  width: 11px;
  height: 11px;
  border-radius: 50%;
  border: 2px solid var(--panel);
  background: var(--action);
  box-shadow: 0 0 0 1px var(--action);
  transform: translate(-50%, 50%);
}
.cursor,
.marker {
  position: absolute;
  top: 0;
  bottom: 0;
  border-left: 1px solid var(--line-strong);
}
.marker {
  border-left: 2px solid var(--qh-amber);
  z-index: 1;
}
.key {
  display: flex;
  align-items: center;
  gap: 6px;
}
.key::before {
  content: '';
  width: 16px;
  border-top: 3px solid var(--action);
}
.limit::before {
  border-top: 2px dashed var(--muted);
}
input[type='range'] {
  min-width: 80px;
}
.stats {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr));
  gap: 10px;
  font-size: 12px;
  color: var(--muted);
}
.stats strong {
  display: block;
  color: var(--ink);
  font: 500 18px/1.3 var(--display);
}
summary {
  cursor: pointer;
  color: var(--action);
  font-size: 13px;
  font-weight: 500;
}
details p {
  margin-top: 5px;
}
</style>
