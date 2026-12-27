<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import type { CareActivity } from '@/bindings/CareActivity';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import { activitySummary, family, rankActivity, type Metric } from '@/lib/system-care/performance/insights';
import type { SystemCareContext } from '@/lib/system-care/contract';
import CareIcon from '../CareIcon.vue';
import AppIcon from '@/components/AppIcon.vue';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ startup: [] }>();
const current = shallowRef<CareActivity>();
const prior = shallowRef<CareActivity>();
const busy = ref(false);
const failed = ref(false);
const query = ref('');
const selected = ref('');
const metric = ref<Metric>('cpuPercent');
const options = [
  { key: 'cpuPercent', title: 'CPU', icon: 'desktop' },
  { key: 'memoryBytes', title: 'Memory', icon: 'layers' },
  { key: 'instances', title: 'Processes', icon: 'batch' },
] as const;
const rows = computed(() => (current.value ? rankActivity(current.value, prior.value, metric.value, query.value) : []));
const choice = computed(() => rows.value.find((r) => r.entry.name === selected.value) ?? rows.value[0]);
const relations = computed(() => (current.value && choice.value ? family(current.value, choice.value.entry.name) : []));
const top = computed(() => rows.value[0]);
const label = computed(() => options.find((o) => o.key === metric.value)!.title);
function value(n: number | null | undefined, m: Metric = metric.value) {
  if (n == null) return '—';
  if (m === 'cpuPercent') return n.toLocaleString(undefined, { maximumFractionDigits: 1 }) + '%';
  return m === 'memoryBytes' ? bytes(n) : n.toLocaleString();
}

let version = 0;
function clear() {
  version++;
  current.value = prior.value = undefined;
  busy.value = failed.value = false;
  selected.value = query.value = '';
}
async function inspect() {
  if (!props.context.visible || props.context.busy || busy.value || document.hidden) return;
  const request = ++version;
  busy.value = true;
  failed.value = false;
  try {
    const next = await call('careActivity');
    if (request !== version) return;
    prior.value = current.value && current.value.observedAt < next.observedAt ? current.value : undefined;
    current.value = next;
  } catch {
    if (request === version) failed.value = true;
  } finally {
    if (request === version) busy.value = false;
  }
}
watch(() => props.context.tabId, clear, { flush: 'sync' });
function cancel() {
  version++;
  busy.value = failed.value = false;
}
const hidden = ref(document.hidden);
watch([() => props.context.visible, () => props.context.revision, hidden], cancel, { flush: 'sync' });
watch(
  () => props.context.checkedActivity,
  (next) => {
    if (
      next &&
      props.context.visible &&
      !hidden.value &&
      !busy.value &&
      (!current.value || next.observedAt > current.value.observedAt)
    ) {
      prior.value = current.value;
      current.value = next;
    }
  },
);
function hide() {
  hidden.value = document.hidden;
}
onMounted(() => {
  document.addEventListener('visibilitychange', hide);
  if (props.context.visible && !document.hidden && props.context.checkedActivity) current.value = props.context.checkedActivity;
  else void inspect();
});
onBeforeUnmount(() => {
  clear();
  document.removeEventListener('visibilitychange', hide);
});
</script>

<template>
  <section v-if="context.visible && !hidden" class="care-card" data-testid="sc-processes">
    <div class="care-actions">
      <CareIcon name="apps" class="object" />
      <h3 class="grow">{{ current ? plural(current.entries.length, 'process group') : 'Activity on this device' }}</h3>
      <span class="badge warn" v-if="current?.partial">Partial list</span>
      <button
        type="button"
        class="btn primary"
        data-testid="sc-process-check"
        :disabled="busy || context.busy || !context.visible"
        @click="inspect"
      >
        <AppIcon name="retry" :size="16" />{{ busy ? 'Checking…' : current ? 'Check again' : 'Check activity' }}
      </button>
      <button type="button" class="btn quiet" v-if="current && !busy" @click="clear">Clear</button>
    </div>
    <p v-if="failed" role="alert" class="note warn">
      Couldn’t read running apps. {{ current ? 'Showing the earlier check.' : 'Try again.' }}
    </p>
    <p v-if="current" class="hint num">
      {{ new Date(current.observedAt).toLocaleTimeString() }} · {{ (current.elapsedMs / 1000).toFixed(2) }} s sample ·
      {{ context.snapshot?.platform === 'windows' ? 'Current Windows session only' : 'Current account only' }}
      <template v-if="current.partial"> · Some processes may be missing.</template>
    </p>
    <p v-else class="hint" role="status">
      {{ busy ? 'Measuring CPU use and memory…' : 'Check which apps and helpers are using resources.' }}
    </p>
    <template v-if="current?.entries.length">
      <div class="care-note" data-testid="sc-process-summary">
        <p>{{ activitySummary(current) }}</p>
        <div
          v-if="
            current.host ||
            current.thermalPressure ||
            current.ioStallPercent !== undefined ||
            current.memoryStallPercent !== undefined
          "
          class="care-actions readings"
        >
          <span v-if="current.host" data-testid="sc-process-host">
            <AppIcon name="desktop" :size="16" />QuireHut main process · {{ value(current.host.cpuPercent, 'cpuPercent') }} CPU ·
            {{ value(current.host.memoryBytes, 'memoryBytes') }}
          </span>
          <span v-if="current.thermalPressure">Heat · {{ current.thermalPressure }}</span>
          <span v-if="current.ioStallPercent !== undefined"
            >Input or output waits · {{ value(current.ioStallPercent, 'cpuPercent') }}</span
          >
          <span v-if="current.memoryStallPercent !== undefined"
            >Memory waits · {{ value(current.memoryStallPercent, 'cpuPercent') }}</span
          >
        </div>
      </div>
      <div class="care-actions">
        <div class="sort" role="group" aria-label="Rank running apps by">
          <button
            v-for="o in options"
            :key="o.key"
            type="button"
            class="btn quiet"
            :aria-pressed="o.key === metric"
            :data-testid="'sc-process-' + o.key"
            @click="
              metric = o.key;
              selected = '';
            "
          >
            <AppIcon :name="o.icon" :size="15" />{{ o.title }}
          </button>
        </div>
        <input
          v-model="query"
          type="search"
          class="input grow"
          aria-label="Find a running app"
          placeholder="Find an app or helper"
          maxlength="160"
        />
      </div>
      <div v-if="choice" class="inspector">
        <div class="ranking scroll" aria-label="Process groups" role="group">
          <button
            v-for="row in rows"
            :key="row.entry.name"
            type="button"
            :aria-pressed="choice.entry.name === row.entry.name"
            :aria-label="row.entry.name + ' · ' + label + ' ' + (row.value == null ? 'unavailable' : value(row.value))"
            @click="selected = row.entry.name"
          >
            <span class="name" dir="auto" :title="row.entry.name">{{ row.entry.name }}</span>
            <span class="num">{{ value(row.value) }}</span>
            <span class="track" aria-hidden="true" :class="{ unknown: row.width === null }"
              ><i v-if="row.width !== null" :style="{ width: row.width + '%' }"
            /></span>
          </button>
        </div>
        <div class="detail">
          <div class="care-actions">
            <AppIcon class="accent" name="desktop" :size="20" />
            <h3 dir="auto">{{ choice.entry.name }}</h3>
          </div>
          <dl>
            <div v-for="o in options" :key="o.key">
              <dt class="hint">{{ o.title }}</dt>
              <dd class="num">{{ value(choice.entry[o.key], o.key) }}</dd>
            </div>
          </dl>
          <p v-if="prior && choice.previous !== undefined" class="change num" data-testid="sc-process-change">
            <AppIcon name="compare" :size="17" />{{ label }} · {{ value(choice.previous) }} → {{ value(choice.value) }}
          </p>
          <p v-else-if="prior" class="hint">No earlier group with this name.</p>
          <p v-else class="hint">Check again to compare groups with the same name.</p>
          <p class="hint" v-if="choice.value === null">This reading is unavailable.</p>
          <p v-else-if="choice === top && choice.value > 0 && metric === 'cpuPercent'" class="hint">
            Highest CPU in this list. Check again during a slowdown to see if it lasts.
          </p>
          <p v-else-if="metric === 'memoryBytes'" class="hint">
            Shared memory may count more than once. High use alone can be normal.
          </p>
          <p v-else class="hint">Helpers can handle syncing or calls. Check the app before quitting it.</p>
          <section v-if="relations.length > 1" class="family" aria-label="Related processes">
            <h4>Parent and related processes</h4>
            <button
              v-for="(row, i) in relations"
              :key="row.name"
              type="button"
              :aria-pressed="choice.entry.name === row.name"
              :class="{ child: i > 0 }"
              @click="
                query = '';
                selected = row.name;
              "
            >
              <AppIcon :name="i ? 'arrow' : 'apps'" :size="15" />
              <bdi class="grow">{{ row.name }}</bdi>
              <span class="num">{{ value(row[metric]) }}</span>
            </button>
            <p class="hint">Direct parent and child names. The numbers stay separate.</p>
          </section>
          <div>
            <button type="button" class="btn" @click="emit('startup')"><AppIcon name="apps" :size="16" />Review startup</button>
          </div>
        </div>
      </div>
      <p v-else class="hint" role="status">No names match this search.</p>
      <details>
        <summary>About this sample</summary>
        <p class="hint">
          The system may shorten names. Memory can include shared pages. CPU is a share of the whole computer. Memory shows
          resident data. The bars use 100% for CPU and the largest visible value for other metrics. Groups combine matching
          process names and may include different apps. A parent relationship cannot establish the owner of a helper. The main
          process includes System Care and other QuireHut work. It excludes separate workers and window processes.
          <template v-if="current.ioStallPercent !== undefined || current.memoryStallPercent !== undefined"
            >Waits show the share of the last ten seconds when any task stalled.</template
          >
          A dash means unavailable. Checks never stop a process.
        </p>
      </details>
    </template>
    <p v-else-if="current" class="hint">No activity could be measured. Your operating system may limit access.</p>
  </section>
</template>

<style scoped>
.object {
  width: 58px;
  height: 58px;
}
.family {
  max-height: 230px;
  overflow: auto;
}
:root[data-theme='contrast'] .track {
  background: var(--stage);
}
:root[data-theme='contrast'] .track i {
  background: var(--ink);
}
:root[data-theme='contrast'] .family [aria-pressed='true'] {
  outline: 1px solid var(--action);
}
.readings {
  margin-top: 7px;
  font-size: 13px;
}
.readings span,
.family button {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.family {
  display: grid;
  gap: 4px;
}
.family h4 {
  font-size: 14px;
  font-weight: 500;
}
.family button {
  border-radius: var(--r);
  text-align: left;
  font-size: 13px;
  padding: 6px;
}
.family .child {
  padding-left: 20px;
}
.family button[aria-pressed='true'],
.family button:hover {
  background: var(--tint);
  color: var(--tint-ink);
}

.accent,
summary {
  color: var(--action);
}
summary {
  cursor: pointer;
  font-size: 13px;
  font-weight: 500;
}
details p {
  margin-top: 7px;
}
.sort {
  display: flex;
  flex-wrap: wrap;
  gap: 3px;
  padding: 3px;
  background: var(--canvas);
  border-radius: var(--r);
}
.sort [aria-pressed='true'] {
  background: var(--panel);
  color: var(--action);
  box-shadow: 0 1px 3px var(--line);
}
input {
  min-width: 0;
  max-width: 100%;
}
.inspector {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(265px, 100%), 1fr));
  gap: 14px;
  align-items: start;
}
.ranking {
  max-height: 304px;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 3px;
  overflow: auto;
  padding: 3px;
}
.ranking button {
  display: grid;
  grid-template-columns: minmax(0, 1fr) max-content;
  gap: 6px 12px;
  padding: 10px 12px;
  text-align: left;
  border-radius: var(--r);
  font-size: 13px;
  color: var(--ink);
}
.name {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.ranking button:hover {
  background: var(--canvas);
}
.ranking button[aria-pressed='true'] {
  background: var(--tint);
  box-shadow: inset 3px 0 var(--action);
  color: var(--tint-ink);
}
.track {
  grid-column: 1/-1;
  background: var(--line);
  height: 5px;
  border-radius: 8px;
  overflow: hidden;
}
.track i {
  display: block;
  height: 100%;
  border-radius: 8px;
  background: linear-gradient(90deg, var(--action), var(--qh-mint));
}
.track.unknown {
  background: repeating-linear-gradient(120deg, var(--line) 0 2px, transparent 2px 6px);
}
.detail {
  display: grid;
  gap: 12px;
  padding: 15px;
  background: var(--canvas);
  border-radius: var(--r);
  overflow-wrap: anywhere;
}
.detail h3 {
  min-width: 0;
  flex: 1;
}
dl {
  display: grid;
  gap: 7px;
  margin: 0;
}
dl div {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}
dd {
  font: 500 16px/1.3 var(--display);
  margin: 0;
}
.change {
  color: var(--tint-ink);
  background: var(--tint);
  padding: 9px;
  border-radius: var(--r);
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
}
</style>
