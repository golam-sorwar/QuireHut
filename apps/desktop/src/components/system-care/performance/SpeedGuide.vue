<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import type { Resource } from '@/bindings/Resource';
import AppIcon from '@/components/AppIcon.vue';
import { settings, savingSettings } from '@/lib/store';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { compareChecks } from '@/lib/system-care/performance/insights';
import { policies, speeds } from '@/lib/system-care/performance/model';
import { cpuPercent, sampleInterval, type Sample } from '@/lib/system-care/performance/monitor';
import { useVitals } from '@/lib/system-care/performance/sampling';

const props = defineProps<{
  context: SystemCareContext;
  waiting: number | null;
  hasUndo: boolean;
  change: (to: Resource) => Promise<boolean>;
}>();
const goals = [
  {
    label: 'Call or recording',
    icon: 'video',
    measure: 'Listen for audio gaps or dropped frames.',
    question: 'Did the interruptions ease?',
  },
  {
    label: 'Editing',
    icon: 'pen',
    measure: 'Repeat the same edit and watch for delays.',
    question: 'Did editing feel smoother?',
  },
  {
    label: 'Batch export',
    icon: 'batch',
    measure: 'Compare similar files. Check completion times in Batch.',
    question: 'Did files finish sooner?',
  },
] as const;
const selected = ref(0);
const goal = computed(() => goals[selected.value]!);
const before = shallowRef<Sample[]>([]);
const after = shallowRef<Sample[]>([]);
const switched = ref(false);
const saving = ref(false);
const response = ref('');
const interrupted = ref(false);
const count = 5;
const active = computed(() => (switched.value ? after.value : before.value));
const target = computed<Resource>(() => (selected.value === 2 ? 'balanced' : 'eco'));
const from = computed(() => before.value[0]?.speed ?? settings.resource);
const ready = computed(() => before.value.length === count);
const compare = computed(() => (after.value.length === count ? compareChecks(before.value, after.value) : null));
const noJobs = computed(() => before.value.every((s) => !s.vitals.running && !s.vitals.activeCount && s.waiting === 0));
const cpu = computed(() =>
  before.value.length === count ? cpuPercent(before.value[0]?.vitals.cpuTicks, before.value.at(-1)!.vitals.cpuTicks) : null,
);
const autoLimited = computed(
  () => from.value === 'auto' && before.value.some((s) => s.vitals.onBattery && s.vitals.platform !== 'macos'),
);
const powerChanged = computed(() =>
  [...before.value, ...after.value].some((s) => s.vitals.onBattery !== before.value[0]?.vitals.onBattery),
);
const metrics = [
  { key: 'cpu', name: 'System CPU', unit: '%' },
  { key: 'running', name: 'Active workers', unit: '' },
  { key: 'waiting', name: 'Waiting', unit: '' },
  { key: 'memory', name: 'Available memory', unit: ' MiB' },
] as const;
function display(n: number | null, unit: string) {
  return n === null ? '—' : n.toLocaleString() + unit;
}
const { due, canStart, start, stop } = useVitals(
  () => props.context,
  (vitals, _at, now) => {
    const prior = active.value.at(-1)?.vitals.observedAt;
    if (!vitals || (prior !== undefined && (vitals.observedAt <= prior || vitals.observedAt - prior >= sampleInterval * 2))) {
      interrupted.value = true;
      return null;
    }
    const list = switched.value ? after : before;
    list.value = [...list.value, { vitals, waiting: props.waiting, speed: settings.resource }];
    return list.value.length === count ? null : now + sampleInterval;
  },
);
function measure() {
  if (!canStart.value || savingSettings.value || (!switched.value && props.hasUndo)) return;
  if (switched.value) after.value = [];
  else before.value = [];
  response.value = '';
  interrupted.value = false;
  start();
}
let revision = 0;
function reset() {
  revision++;
  stop();
  before.value = [];
  after.value = [];
  response.value = '';
  interrupted.value = switched.value = false;
}
watch([selected, () => props.context.revision, () => props.context.tabId], reset, { flush: 'sync' });
watch(
  () => settings.resource,
  () => {
    if (!saving.value) reset();
  },
  { flush: 'sync' },
);
watch(
  () => props.hasUndo,
  (on) => {
    if (!on) reset();
  },
  { flush: 'sync' },
);
async function confirm() {
  if (
    !ready.value ||
    settings.resource !== from.value ||
    props.hasUndo ||
    saving.value ||
    due.value !== null ||
    !props.context.visible ||
    props.context.busy ||
    document.hidden
  )
    return;
  const generation = revision;
  saving.value = true;
  const confirmed = await props.change(target.value);
  saving.value = false;
  if (generation !== revision) return;
  if (confirmed && settings.resource === target.value) switched.value = true;
  else reset();
}
</script>

<template>
  <div class="guide" data-testid="sc-protect-guide">
    <div role="group" class="goals" aria-label="What to protect">
      <button
        v-for="(g, i) in goals"
        :key="g.label"
        type="button"
        class="btn quiet"
        :disabled="saving || !!savingSettings || due !== null || hasUndo"
        :aria-pressed="selected === i"
        @click="selected = i"
      >
        <AppIcon :name="g.icon" :size="17" />{{ g.label }}
      </button>
    </div>
    <template v-if="hasUndo && !switched && !saving">
      <p class="hint">Keep or undo the last change before comparing another speed.</p>
    </template>
    <template v-else-if="!switched && !saving && settings.resource === target">
      <p class="care-note">{{ speeds[target] }} is already selected. {{ policies[target] }}</p>
    </template>
    <template v-else>
      <div class="steps">
        <div
          v-for="(title, i) in ['Measure', 'Change speed', 'Compare']"
          :key="title"
          :class="{ completed: [ready, switched, !!compare][i], current: i === (switched ? 2 : ready ? 1 : 0) }"
        >
          <AppIcon v-if="[ready, switched, !!compare][i]" name="check" :size="16" /><span v-else>{{ i + 1 }}</span> {{ title }}
        </div>
      </div>
      <template v-if="!ready || (switched && !compare)">
        <h3>{{ switched ? 'Try the same work again' : 'Check with your usual work running' }}</h3>
        <p class="hint">{{ goal.measure }} Each check takes about eight seconds. Leaving stops the measurement.</p>
        <p v-if="switched" class="hint">New files use {{ speeds[target] }}. Let active files finish first.</p>
        <div class="care-actions">
          <button
            v-if="due === null"
            type="button"
            class="btn primary"
            :disabled="!canStart || saving || !!savingSettings"
            data-testid="sc-guide-measure"
            @click="measure"
          >
            <AppIcon name="play" :size="16" />{{ switched ? 'Check again' : 'Start first check' }}
          </button>
          <template v-else>
            <progress :max="count" :value="active.length" :aria-label="'Measuring ' + goal.label" class="grow"></progress>
            <span class="hint">{{ active.length }} / {{ count }}</span>
            <button type="button" class="btn" @click="stop">Stop</button>
          </template>
        </div>
        <p v-if="interrupted" role="status" class="note warn">Reading interrupted. Start this check again.</p>
      </template>
      <template v-else-if="!switched">
        <div class="care-note" data-testid="sc-guide-preview">
          <h3>{{ speeds[from] }} → {{ speeds[target] }}</h3>
          <p>
            {{ policies[target] }}
            {{ target === 'eco' ? 'Batches may take longer.' : 'Running more files together can use more memory.' }}
          </p>
          <p v-if="autoLimited">Automatic already limits new work to one file on battery.</p>
          <p v-if="noJobs">No QuireHut jobs observed. This only affects future starts.</p>
          <p v-else>Already active files continue. Paused jobs stay paused.</p>
        </div>
        <div v-if="cpu !== null" class="care-actions" data-testid="sc-guide-before">
          <span class="hint">System CPU before</span>
          <span class="meter grow" aria-hidden="true"><i :style="{ width: cpu + '%' }"></i></span>
          <span class="num">{{ cpu }}%</span>
        </div>
        <p class="hint">This saves your speed across restarts. Undo here before closing this tab or changing speed elsewhere.</p>
        <div class="care-actions">
          <button
            type="button"
            class="btn primary"
            :disabled="!canStart || saving || !!savingSettings"
            data-testid="sc-guide-save"
            @click="confirm"
          >
            <AppIcon name="check" :size="16" />Save {{ speeds[target] }} speed
          </button>
          <button type="button" class="btn quiet" :disabled="saving || !!savingSettings" @click="reset">Start over</button>
        </div>
      </template>
      <template v-else-if="compare">
        <div class="summary num" data-testid="sc-guide-summary">
          <span class="hint">Averages</span><span>{{ speeds[from] }}</span
          ><span>{{ speeds[target] }}</span>
          <template v-for="row in metrics" :key="row.key">
            <span>{{ row.name }}</span>
            <span
              >{{ display(compare.before[row.key], row.unit)
              }}<span v-if="row.key === 'cpu' && compare.before.cpu !== null" class="meter" aria-hidden="true"
                ><i :style="{ width: compare.before.cpu + '%' }" /></span
            ></span>
            <span
              >{{ display(compare.after[row.key], row.unit)
              }}<span v-if="row.key === 'cpu' && compare.after.cpu !== null" class="meter" aria-hidden="true"
                ><i :style="{ width: compare.after.cpu + '%' }" /></span
            ></span>
          </template>
        </div>
        <p class="hint">
          A dash means unavailable. {{ powerChanged ? 'Power changed between readings.' : '' }} The workload may differ. These
          figures cannot measure the result for you.
        </p>
        <h3>{{ goal.question }}</h3>
        <div role="group" :aria-label="goal.question" class="care-actions">
          <button
            type="button"
            v-for="result in ['Yes', 'No', 'Unsure']"
            :key="result"
            class="btn"
            :aria-pressed="response === result"
            @click="response = result"
          >
            {{ result }}
          </button>
          <button type="button" class="btn quiet" :disabled="!canStart || !!savingSettings" @click="measure">
            <AppIcon name="retry" :size="16" />Repeat
          </button>
        </div>
        <p role="status" v-if="response">
          {{
            response === 'Yes'
              ? 'Keep this speed if the trade-off works for you.'
              : response === 'No'
                ? 'Undo the speed change to restore your earlier choice.'
                : 'Try a similar workload again before deciding.'
          }}
        </p>
      </template>
    </template>
  </div>
</template>

<style scoped>
.guide {
  display: grid;
  gap: 12px;
}
.goals,
.steps {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}
.goals {
  padding: 4px;
  background: var(--canvas);
  border-radius: var(--r);
}
.goals button {
  flex: 1;
}
.guide button[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
  box-shadow: inset 0 0 0 1px var(--action);
}
.steps div {
  display: flex;
  gap: 6px;
  align-items: center;
  padding: 8px 0;
  border-bottom: 3px solid var(--line);
  font-size: 13px;
  flex: 1;
  min-width: 100px;
  color: var(--muted);
}
.steps .completed,
.steps .current {
  color: var(--action);
  border-color: var(--action);
}
.steps span {
  border-radius: 50%;
  background: var(--canvas);
  height: 22px;
  width: 22px;
  display: grid;
  place-items: center;
}
.steps .current span {
  background: var(--tint);
  color: var(--tint-ink);
}
.summary {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 7px;
  padding: 14px;
  background: var(--canvas);
  border-radius: var(--r);
  font-size: 13px;
  overflow-wrap: anywhere;
}
.summary span:not(:nth-child(3n + 1)) {
  text-align: right;
}
.summary span:nth-child(3n) {
  font-weight: 500;
  color: var(--action);
}
.meter {
  display: block;
  height: 6px;
  border-radius: 20px;
  overflow: hidden;
  background: var(--line);
}
.meter i {
  display: block;
  height: 100%;
  border-radius: 20px;
  background: linear-gradient(90deg, var(--action), var(--qh-mint));
}
.summary .meter {
  margin-top: 5px;
}
progress {
  accent-color: var(--action);
  min-width: 90px;
}
</style>
