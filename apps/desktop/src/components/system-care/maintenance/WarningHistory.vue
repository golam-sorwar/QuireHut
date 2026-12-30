<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { CareMonitorStatus } from '@/bindings/CareMonitorStatus';
import AppIcon from '@/components/AppIcon.vue';
import { gib } from '@/lib/system-care/maintenance/model';
import { historySeries, explainMissing, type Signal } from '@/lib/system-care/maintenance/history';
import { bytes, plural } from '@/lib/format';

const props = defineProps<{ status: CareMonitorStatus }>();
const emit = defineEmits<{ review: [task: 'space' | 'performance'] }>();
const preferred = ref<Signal>();
const selected = ref<number>();
const signal = computed<Signal>(() =>
  !props.status.settings.minimumGiB
    ? 'cpu'
    : !props.status.settings.cpuPercent
      ? 'space'
      : (preferred.value ?? (props.status.highCpu && !props.status.lowSpace ? 'cpu' : 'space')),
);
const series = computed(() => historySeries(props.status.history, signal.value, props.status.settings));
const current = computed(() => series.value.points.find((p) => p.entry.at === selected.value) ?? series.value.points.at(-1));
const title = computed(() => (signal.value === 'space' ? 'Free temporary space' : 'Processor use'));
const statusText = computed(() => {
  const s = series.value;
  if (s.repeated === 'work') return 'Three checks waited for jobs. Readings resume when work finishes.';
  if (s.repeated === 'power') return 'Three checks waited for power. Connect a charger or adjust the power rule.';
  if (s.repeated === 'quiet') return 'Three checks fell in quiet hours. Checks resume after 07:00 local time.';
  if (!s.measured) return 'No usable readings for this check yet.';
  if (!s.crossed) return 'No measured value crossed this threshold.';
  if (s.longest === 1) return plural(s.crossed, 'isolated reading') + ' beyond the threshold.';
  return plural(s.episodes, 'period') + ' beyond the threshold. Longest run · ' + plural(s.longest, 'check') + '.';
});
function label(value: number) {
  return signal.value === 'space' ? gib(value) : value + '%';
}
function describe(p: ReturnType<typeof historySeries>['points'][number]) {
  if (p.value === null) return explainMissing(p.entry.reason, signal.value);
  const crossing = signal.value === 'space' ? 'low space' : 'high CPU';
  // The threshold is chosen in GiB. A reading uses the same unit as everywhere else on this page.
  return (signal.value === 'space' ? bytes(p.value) : label(p.value)) + ' · ' + (p.beyond ? crossing : 'within threshold');
}
watch(
  () => props.status.settings,
  (next, old) => {
    if (next.intervalMinutes !== old.intervalMinutes || next.cpuPercent !== old.cpuPercent || next.minimumGiB !== old.minimumGiB)
      selected.value = undefined;
  },
);
</script>

<template>
  <div class="history" data-testid="sc-warning-trend">
    <div class="care-actions">
      <AppIcon name="history" :size="18" />
      <h3 class="grow">{{ title }}</h3>
      <div v-if="status.settings.minimumGiB && status.settings.cpuPercent" class="switch" role="group" aria-label="Warning chart">
        <button type="button" class="btn quiet" :aria-pressed="signal === 'space'" @click="preferred = 'space'">Space</button>
        <button type="button" class="btn quiet" :aria-pressed="signal === 'cpu'" @click="preferred = 'cpu'">CPU</button>
      </div>
    </div>
    <div class="care-actions hint">
      <span class="grow"
        >{{ plural(series.measured, 'reading') }} · {{ series.skipped }} deferred · {{ plural(series.gapCount, 'gap') }}</span
      >
      <span class="threshold">Threshold {{ label(series.limit) }}</span>
    </div>
    <div class="bars" role="group" :aria-label="title + ' from oldest to newest'">
      <button
        type="button"
        v-for="(p, i) in series.points"
        :key="i"
        :aria-pressed="current === p"
        @click="selected = p.entry.at"
        :aria-label="new Date(p.entry.at).toLocaleString() + ' · ' + describe(p) + (p.gap ? ' after a gap' : '')"
        :title="new Date(p.entry.at).toLocaleTimeString() + ' · ' + describe(p)"
        :class="{ unknown: p.value === null, crossed: p.beyond, gap: p.gap }"
      >
        <i v-if="p.value !== null" :style="{ height: (100 * p.value) / series.scale + '%' }" />
      </button>
      <span aria-hidden="true" :style="{ bottom: (100 * series.limit) / series.scale + '%' }" />
    </div>
    <div v-if="current" class="care-actions num">
      <span class="hint">{{ new Date(current.entry.at).toLocaleString() }}</span>
      <span class="grow" :class="{ caution: current.beyond }">{{ describe(current) }}</span>
      <button v-if="current !== series.points.at(-1)" type="button" class="btn quiet" @click="selected = undefined">
        Latest
      </button>
    </div>
    <p v-if="series.measured < series.points.length || series.gapCount" class="hint">
      Stripes mark missing readings. A break marks a time gap or clock change.
    </p>
    <div class="care-actions">
      <p class="grow" data-testid="sc-trend-insight">{{ statusText }}</p>
      <button
        v-if="signal === 'space' && (status.lowSpace || series.crossed)"
        type="button"
        class="btn"
        @click="emit('review', 'space')"
      >
        <AppIcon name="folder" :size="16" />Check job space
      </button>
      <button
        v-if="signal === 'cpu' && (status.highCpu || series.crossed)"
        type="button"
        class="btn"
        @click="emit('review', 'performance')"
      >
        <AppIcon name="desktop" :size="16" />Open Performance
      </button>
    </div>
  </div>
</template>
<style scoped>
.history {
  display: grid;
  gap: 11px;
  background: var(--canvas);
  padding: 14px;
  border-radius: var(--r);
}
.switch {
  display: flex;
  gap: 3px;
  padding: 3px;
}
.switch [aria-pressed='true'] {
  background: var(--panel);
  color: var(--action);
  box-shadow: 0 1px 3px var(--line);
}
.bars {
  position: relative;
  display: flex;
  gap: 4px;
  height: 76px;
  margin: 2px 3px;
}
.bars > span {
  position: absolute;
  left: 0;
  right: 0;
  border-bottom: 1px dashed var(--muted);
  pointer-events: none;
}
.threshold::before {
  content: '';
  display: inline-block;
  width: 16px;
  border-bottom: 1px dashed var(--muted);
  vertical-align: middle;
  margin-right: 6px;
}
.bars button {
  position: relative;
  display: flex;
  flex: 1;
  align-items: flex-end;
  background: var(--line);
  border-radius: 4px;
  padding: 0;
  min-width: 0;
}
.bars button[aria-pressed='true'] {
  box-shadow: 0 0 0 1px var(--ink);
}
.bars button:hover {
  background: var(--line-strong);
}
.bars i {
  display: block;
  width: 100%;
  border-radius: 4px;
  background: linear-gradient(to top, var(--action), var(--qh-mint));
}
.bars .unknown {
  background: repeating-linear-gradient(120deg, var(--line-strong) 0 1px, transparent 1px 5px);
}
.bars .gap {
  margin-left: 8px;
}
.bars .crossed i {
  background: var(--qh-amber);
  min-height: 4px;
}
.bars .crossed::after {
  content: '';
  position: absolute;
  bottom: -6px;
  left: calc(50% - 3px);
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--warn);
}
.caution {
  color: var(--warn);
}
.history p.grow {
  flex: 1 1 180px;
}
</style>
