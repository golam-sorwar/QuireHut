<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { CareVitals } from '@/bindings/CareVitals';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { estimate, gib, previewReview, previewWeek } from '@/lib/system-care/maintenance/model';
import {
  blocked,
  historyLimit,
  nextReview,
  observeSpace,
  recordReview,
  type Interval,
  type ReviewEntry,
  type SpaceWarning,
} from '@/lib/system-care/maintenance/monitor';
import { useVitals } from '@/lib/system-care/performance/sampling';

const props = defineProps<{ context: SystemCareContext; paused: boolean; capture: boolean; protectedWork: boolean }>();
const interval = ref<Interval>(5);
const first = ref('');
const quiet = ref(false);
const fixed = ref(false);
const mainsOnly = ref(false);
const threshold = ref<number | ''>(2);
const minimum = computed(() => estimate(threshold.value === '' ? null : threshold.value));
const weekly = computed(() => interval.value === 'weekly');
const firstAt = computed(() => (weekly.value && first.value ? new Date(first.value).getTime() : null));
const history = shallowRef<ReviewEntry[]>([]);
const latest = computed(() => history.value[0]);
const warning = shallowRef<SpaceWarning>({ open: false, last: null });
const activeMinimum = ref(0);
const { start, stop, due, reading, canStart } = useVitals(() => props.context, receive, defer);
const scheduled = computed(() => due.value !== null);

function plan(now: number) {
  return previewWeek(now, firstAt.value, quiet.value ? { start: 22 * 60, end: 7 * 60 } : undefined, weekly.value && fixed.value);
}
const preview = computed(() => plan(Date.now()));
const valid = computed(
  () =>
    !!minimum.value &&
    (!weekly.value || (firstAt.value !== null && Number.isFinite(firstAt.value) && !!preview.value.next)) &&
    previewReview({ ...preview.value, now: Date.now() }).nextMinute !== null,
);

function clear() {
  history.value = [];
  activeMinimum.value = 0;
  warning.value = { open: false, last: null };
}
watch(() => props.context.tabId, clear);

function begin() {
  if (!canStart.value || !valid.value || !minimum.value) return;
  if (activeMinimum.value !== minimum.value) warning.value = { open: false, last: null };
  else warning.value = observeSpace(warning.value, null, minimum.value);
  activeMinimum.value = minimum.value;
  start(firstAt.value ?? Date.now());
}

function record(at: number, now: number, outcome: ReviewEntry['outcome'], detail: string) {
  history.value = recordReview(history.value, { due: at, checked: now, outcome, detail });
}

function defer(at: number, now: number, nativeReason = '') {
  const local = previewReview({
    ...plan(now),
    now,
    paused: props.paused,
    protectedWork: props.protectedWork,
  });
  const reason = props.capture ? 'Waiting for Capture to finish and save.' : local.reason || nativeReason;
  if (!reason) return false;
  warning.value = observeSpace(warning.value, null, activeMinimum.value);
  record(at, now, 'Deferred', reason);
  return true;
}

function receive(value: CareVitals | null, at: number, now: number) {
  if (defer(at, now, value ? blocked(value, mainsOnly.value) : '')) return 'deferred' as const;
  const free = value && !value.scratchMissing ? value.scratchFree : null;
  const before = warning.value.open;
  const limit = activeMinimum.value;
  warning.value = observeSpace(warning.value, free, limit);
  const { open, last } = warning.value;
  if (last === null) {
    record(
      at,
      now,
      'Unavailable',
      value?.scratchMissing ? 'Temporary folder missing. Check Settings.' : 'No fresh space reading.',
    );
  } else {
    const status = open ? 'Warning' : before ? 'Recovered' : 'Checked';
    const detail = gib(free) + ' free · ' + gib(limit) + ' requested.';
    record(at, now, status, detail + (!open && last === 'low' ? ' Check again to confirm.' : ''));
  }
  return nextReview(interval.value, at, now);
}
</script>

<template>
  <section class="care-card">
    <div class="care-actions">
      <AppIcon class="accent" name="history" :size="18" />
      <h3 class="grow">Temporary space checks</h3>
      <span class="badge">{{ scheduled ? (reading ? 'Checking…' : 'Scheduled') : 'Off' }}</span>
    </div>
    <div class="care-actions">
      <label class="field">
        <span class="label">Frequency</span>
        <select class="select" v-model="interval" :disabled="scheduled" data-testid="sc-maintenance-frequency">
          <option :value="1">Every minute</option>
          <option :value="5">Every 5 minutes</option>
          <option :value="15">Every 15 minutes</option>
          <option value="weekly">Weekly</option>
        </select>
      </label>
      <label v-if="weekly" class="field">
        <span class="label">First check (local)</span>
        <input type="datetime-local" class="input" v-model="first" :disabled="scheduled" data-testid="sc-maintenance-first" />
      </label>
      <label class="field">
        <span class="label">Warn below (GiB)</span>
        <input
          type="number"
          min="0"
          step="any"
          class="input num"
          v-model="threshold"
          :disabled="scheduled"
          data-testid="sc-maintenance-threshold"
        />
      </label>
    </div>
    <details>
      <summary>Quiet hours and power</summary>
      <label class="row"
        ><input type="checkbox" v-model="quiet" :disabled="scheduled" data-testid="sc-maintenance-quiet" />Quiet hours from 22:00
        to 07:00</label
      >
      <label v-if="weekly" class="row">
        <input type="checkbox" v-model="fixed" :disabled="scheduled" />Only during the selected hour
      </label>
      <label class="row">
        <input type="checkbox" v-model="mainsOnly" :disabled="scheduled" data-testid="sc-maintenance-mains" />Only on external
        power
      </label>
    </details>
    <p v-if="mainsOnly && context.snapshot?.onBattery == null" class="hint">Power unknown. Checks wait for confirmation.</p>
    <p v-if="!valid" class="note warn">
      {{
        !minimum ? 'Enter a positive warning threshold.' : 'Choose an available hour and a first date no more than a year ago.'
      }}
    </p>
    <p v-else-if="weekly && !scheduled && preview.next" class="hint">
      {{ preview.triggers.length > 1 ? 'One check now covers missed weeks.' : '' }} Next check
      {{ preview.next.toLocaleString() }}.
    </p>
    <p class="hint">Leaving this screen or refreshing stops these checks.</p>
    <div class="care-actions">
      <button
        v-if="!scheduled"
        type="button"
        class="btn primary"
        :disabled="!valid || !canStart"
        data-testid="sc-maintenance-start"
        @click="begin"
      >
        <AppIcon name="play" :size="16" />Start checks
      </button>
      <button v-else type="button" class="btn" data-testid="sc-maintenance-stop" @click="stop">
        <AppIcon name="pause" :size="16" />Stop checks
      </button>
      <span v-if="due !== null" class="num" data-testid="sc-maintenance-due">Due {{ new Date(due).toLocaleString() }}</span>
      <button v-else-if="history.length" type="button" class="btn quiet" data-testid="sc-maintenance-clear" @click="clear">
        Clear history
      </button>
    </div>
    <p v-if="warning.open" class="note warn" role="status" data-testid="sc-maintenance-warning">
      Low temporary space · {{ gib(activeMinimum) }} requested.
      {{
        !scheduled || !warning.last
          ? 'No recent reading.'
          : warning.last === 'enough'
            ? 'Waiting for a second reading to confirm recovery.'
            : ''
      }}
    </p>
    <p v-if="latest" class="care-note" role="status" data-testid="sc-maintenance-latest">
      {{ latest.outcome }} · {{ new Date(latest.checked).toLocaleTimeString() }} · {{ latest.detail }}
    </p>
    <details>
      <summary>When warnings appear</summary>
      <p class="hint">Two low readings or one zero trigger a warning. Two readings at or above the threshold clear it.</p>
      <p class="hint">Busy checks retry every minute. No folder scans. History stays in this tab.</p>
    </details>
    <details v-if="history.length">
      <summary>Recent checks ({{ history.length }} of {{ historyLimit }})</summary>
      <ul class="care-list" data-testid="sc-maintenance-history">
        <li v-for="(entry, index) in history" :key="index">
          <strong>{{ entry.outcome }}</strong>
          <span class="grow">{{ entry.detail }}</span>
          <span class="hint num"
            >Due {{ new Date(entry.due).toLocaleString() }} · Reviewed {{ new Date(entry.checked).toLocaleString() }}</span
          >
        </li>
      </ul>
    </details>
  </section>
</template>

<style scoped>
.accent {
  color: var(--action);
}
.care-list strong {
  font-weight: 500;
}
.field,
.input,
.select {
  max-width: 100%;
  min-width: 0;
}
input[type='number'] {
  max-width: 10em;
}
details[open] > * + * {
  margin-top: 7px;
}
summary {
  font-size: 13px;
  font-weight: 500;
  color: var(--action);
  cursor: pointer;
}
</style>
