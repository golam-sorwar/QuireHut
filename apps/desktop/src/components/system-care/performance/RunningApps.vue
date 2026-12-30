<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import type { CareActivity } from '@/bindings/CareActivity';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import { family, rankActivity, type Metric } from '@/lib/system-care/performance/insights';
import type { SystemCareContext } from '@/lib/system-care/contract';
import CareIcon from '../CareIcon.vue';
import NativeAppIcon from '../NativeAppIcon.vue';
import {
  appArtwork,
  coreShare,
  groupedActivity,
  memoryMeasure,
  nativeShare,
  programCount,
  share,
  speedVerdict,
} from '@/lib/system-care/performance/accuracy';
import AppIcon from '@/components/AppIcon.vue';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ startup: [] }>();
const current = shallowRef<CareActivity>();
const prior = shallowRef<CareActivity>();
const busy = ref(false);
const failed = ref(false);
const query = ref('');
const selected = ref<string>();
const quitStatus = ref('');
const forceConfirm = ref('');
async function quitSelected(token: string, name: string, force: boolean) {
  if (force && forceConfirm.value !== token) {
    forceConfirm.value = token;
    quitStatus.value = `Force quitting ${name} can lose unsaved work. Click Confirm force quit to proceed.`;
    return;
  }
  forceConfirm.value = '';
  quitStatus.value = '';
  try {
    await call('careQuitApp', { token, force });
    quitStatus.value = force ? `Sent force quit to ${name}.` : `Asked ${name} to close normally.`;
    void inspect();
  } catch {
    quitStatus.value = `Could not close ${name}. Refresh running apps and try again.`;
  }
}
const metric = ref<Metric>('cpuPercent');
const options = [
  { key: 'cpuPercent', title: 'CPU', icon: 'desktop' },
  { key: 'memoryBytes', title: 'Memory', icon: 'layers' },
  { key: 'instances', title: 'Processes', icon: 'batch' },
] as const;
const artwork = computed(() => appArtwork(props.context.checkedApps));
const platform = computed(() => props.context.snapshot?.platform);
const cores = computed(() => current.value?.cores ?? props.context.snapshot?.cores);
const verdict = computed(() => {
  const found = speedVerdict(current.value, !!props.context.snapshot?.activeCount);
  return measuring.value && found.label === 'Unknown'
    ? { label: 'Measuring', detail: 'No new processor value yet. Check again in a moment.' }
    : found;
});
const count = computed(() => programCount(current.value));
const groups = computed(() => (current.value ? groupedActivity(current.value) : []));
const ranked = computed(() => {
  const sample = current.value;
  if (!sample) return [];
  const needle = query.value.trim().toLowerCase();
  const entries = groups.value.filter((group) => !needle || group.parts.some((part) => part.name.toLowerCase().includes(needle)));
  const before = prior.value ? { ...prior.value, entries: groupedActivity(prior.value) } : undefined;
  return rankActivity({ ...sample, entries }, before, metric.value, '');
});
const rows = computed(() => {
  // Idle programs remain searchable. Keep the table short even on a large workstation.
  const list =
    !query.value.trim() && metric.value === 'cpuPercent' && current.value?.totalCpuPercent != null
      ? ranked.value.filter((row) => (row.value ?? 0) > 0)
      : ranked.value;
  return list.slice(0, 10);
});
// Without a figure for the whole computer the first app opens by itself. The first reading decides this. If each
// one did, an app could open under the pointer, and the click meant to open it would close it for good.
const firstOpen = ref(false);
function openFirst() {
  selected.value = firstOpen.value ? rows.value[0]?.entry.name : undefined;
}
watch(
  current,
  (next, before) => {
    if (!next || before) return;
    firstOpen.value = next.totalCpuPercent == null;
    openFirst();
  },
  { flush: 'sync' },
);
const choice = computed(() => rows.value.find((r) => r.entry.name === selected.value));
// Earlier readings had the figure, so this one only came too early for a new value. That is not 0%.
const measuring = computed(() => !!current.value && !firstOpen.value && current.value.totalCpuPercent == null);
const parts = computed(() => groups.value.find((group) => group.name === choice.value?.entry.name)?.parts ?? []);
const relations = computed(() => (current.value && choice.value ? family(current.value, choice.value.entry.name) : []));
const remaining = computed(() => {
  const sample = current.value;
  if (!sample || query.value.trim() || metric.value !== 'cpuPercent') return undefined;
  if (sample.totalCpuPercent == null || sample.systemCpuPercent == null) return null;
  const shown = rows.value.reduce((sum, row) => sum + (row.entry.cpuPercent ?? 0), 0);
  return Math.max(0, sample.totalCpuPercent - shown);
});
const label = computed(() => options.find((o) => o.key === metric.value)!.title);
function value(n: number | null | undefined, m: Metric = metric.value) {
  if (n == null) return 'Unavailable';
  if (m === 'cpuPercent') return share(n);
  return m === 'memoryBytes' ? bytes(n) : n.toLocaleString();
}

let version = 0;
function clear() {
  version++;
  current.value = prior.value = undefined;
  busy.value = failed.value = false;
  selected.value = undefined;
  query.value = '';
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
  prior.value = current.value = undefined;
  selected.value = undefined;
  busy.value = failed.value = false;
}
const hidden = ref(document.hidden);
watch([metric, query], openFirst);
watch(
  [() => props.context.visible, () => props.context.revision, hidden],
  () => {
    cancel();
    if (props.context.visible && !hidden.value) current.value = props.context.checkedActivity;
  },
  { flush: 'sync' },
);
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
      failed.value = false;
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
      <CareIcon name="speed" class="object" />
      <div class="grow">
        <h3>Running apps</h3>
        <p v-if="count" class="hint">
          {{ current?.limited || current?.skipped ? 'At least ' : '' }}{{ plural(count, 'program') }} measured
          <template v-if="current?.partial"> · Partial list</template>
        </p>
      </div>
      <button type="button" class="btn" data-testid="sc-process-check" :disabled="busy || context.busy" @click="inspect">
        <AppIcon name="retry" :size="16" />{{ busy ? 'Checking…' : current ? 'Check again' : 'Check activity' }}
      </button>
    </div>
    <p v-if="failed" role="alert" class="note warn">
      Couldn’t read running apps. {{ current ? 'Showing the earlier check.' : 'Try again.' }}
    </p>
    <p v-if="!current && busy" role="status">Measuring processor use and memory…</p>
    <template v-if="current">
      <div class="summary" data-testid="sc-process-summary">
        <div class="grow">
          <h3>{{ verdict.label }}</h3>
          <p>{{ verdict.detail }}</p>
        </div>
        <span class="num" v-if="current.totalCpuPercent != null">{{ coreShare(current.totalCpuPercent, cores) }}</span>
      </div>
      <div v-if="groups.length" class="care-actions">
        <input
          v-model="query"
          type="search"
          class="input grow"
          aria-label="Find a running app"
          placeholder="Find an app or helper"
          maxlength="160"
        />
        <div class="sort" role="group" aria-label="Rank running apps by">
          <button
            v-for="o in options"
            :key="o.key"
            type="button"
            class="btn quiet"
            :aria-pressed="o.key === metric"
            :data-testid="'sc-process-' + o.key"
            @click="metric = o.key"
          >
            <AppIcon :name="o.icon" :size="15" />{{ o.title }}
          </button>
        </div>
      </div>
      <div v-if="rows.length" class="ranking" role="group" aria-label="Process groups">
        <h4 v-if="query.trim()">{{ ranked.length > 10 ? 'First 10 of ' : '' }}{{ plural(ranked.length, 'match', 'matches') }}</h4>
        <h4 v-else-if="metric === 'cpuPercent'">The {{ rows.length }} busiest</h4>
        <h4 v-else>Top {{ rows.length }} by {{ label.toLowerCase() }}</h4>
        <div v-for="row in rows" :key="row.entry.name" class="group">
          <button
            type="button"
            class="item"
            :aria-expanded="choice?.entry.name === row.entry.name"
            @click="selected = choice?.entry.name === row.entry.name ? '' : row.entry.name"
          >
            <NativeAppIcon v-if="artwork(row.entry.name)" :token="artwork(row.entry.name)" :name="row.entry.name" :size="48" />
            <CareIcon v-else name="apps" class="icon" />
            <span class="name">
              <bdi>{{ row.entry.name }}</bdi>
              <span class="hint">{{
                metric === 'instances'
                  ? share(row.entry.cpuPercent) + ' CPU'
                  : plural(row.entry.instances, 'process', 'processes')
              }}</span>
              <span class="track" aria-hidden="true"><i v-if="row.width !== null" :style="{ width: row.width + '%' }" /></span>
            </span>
            <span class="num">{{ metric === 'cpuPercent' ? coreShare(row.value, cores) : value(row.value) }}</span>
            <AppIcon name="chevron" :size="14" />
          </button>
          <div class="detail" v-if="choice?.entry.name === row.entry.name">
            <p>{{ share(row.entry.cpuPercent) }} of total CPU · {{ nativeShare(platform, row.entry.cpuPercent, cores) }}</p>
            <p>{{ memoryMeasure(platform) }} · {{ value(row.entry.memoryBytes, 'memoryBytes') }}</p>
            <p v-if="prior && choice.previous !== undefined" class="change num" data-testid="sc-process-change">
              {{ label }} · {{ value(choice.previous) }} → {{ value(choice.value) }}
            </p>
            <div v-if="row.entry.quitToken" class="care-actions">
              <button
                type="button"
                class="btn"
                data-testid="sc-quit-app"
                :disabled="busy"
                @click="quitSelected(row.entry.quitToken, row.entry.name, false)"
              >
                Quit app
              </button>
              <button
                type="button"
                class="btn"
                data-testid="sc-force-quit-app"
                :disabled="busy"
                @click="quitSelected(row.entry.quitToken, row.entry.name, true)"
              >
                {{ forceConfirm === row.entry.quitToken ? 'Confirm force quit' : 'Force quit' }}
              </button>
            </div>
            <p v-if="quitStatus" class="hint" role="status">{{ quitStatus }}</p>
            <section v-if="parts.length > 1 || relations.length > 1" class="family" aria-label="Related processes">
              <h4>{{ parts.length > 1 ? 'Included in this app' : 'Related processes · measured separately' }}</h4>
              <div v-for="part in parts.length > 1 ? parts : relations" :key="part.name" class="care-actions">
                <bdi class="grow">{{ part.name }}</bdi><span>{{ plural(part.instances, 'process', 'processes') }}</span>
                <span class="num">{{ value(part[metric]) }}</span>
              </div>
            </section>
            <div>
              <button type="button" class="btn" @click="emit('startup')"><AppIcon name="apps" :size="16" />Review startup</button>
            </div>
          </div>
        </div>
      </div>
      <p v-else-if="query.trim()" class="hint" role="status">No names match this search.</p>
      <p v-else-if="!groups.length" class="hint">No app measurements available.</p>
      <p v-else class="hint">No measured app showed processor use.</p>
      <div v-if="remaining !== undefined" class="item rest">
        <CareIcon name="gear" class="icon" />
        <span class="name"
          >Everything else
          <span class="hint">System, other accounts and remaining apps</span>
        </span>
        <span class="num">{{ measuring ? 'Measuring…' : coreShare(remaining, cores) }}</span>
      </div>
      <details>
        <summary>Detailed · {{ new Date(current.observedAt).toLocaleTimeString() }}</summary>
        <p>Whole computer · {{ share(current.totalCpuPercent) }} CPU</p>
        <p>System and other accounts · {{ share(current.systemCpuPercent) }} CPU, including unmatched work</p>
        <p v-if="remaining === null && current.totalCpuPercent != null">
          The counters updated at different times. Their difference is unavailable.
        </p>
        <p>
          {{ platform === 'windows' ? 'Current Windows session' : 'Current account' }} ·
          {{ (current.elapsedMs / 1000).toFixed(2) }} seconds · {{ memoryMeasure(platform) }}
        </p>
        <p>Only names in this account are listed. Apps with the same process name share a row. A helper needs a stable parent.</p>
        <p v-if="current.limited">The process table could not be read in full. Check again.</p>
        <p v-if="current.skipped">{{ current.skipped }} unavailable or closed during the check.</p>
        <p v-if="current.changed">{{ current.changed }} without matching processor readings.</p>
        <p v-if="current.memoryMissing">{{ current.memoryMissing }} without a memory reading.</p>
        <p v-if="current.host" data-testid="sc-process-host">
          QuireHut main process · {{ share(current.host.cpuPercent) }} CPU · {{ value(current.host.memoryBytes, 'memoryBytes') }}
        </p>
        <p v-if="current.thermalPressure">Heat · {{ current.thermalPressure }}</p>
        <p v-if="current.ioStallPercent !== undefined">Input or output waits · {{ share(current.ioStallPercent) }}</p>
        <p v-if="current.memoryStallPercent !== undefined">Memory waits · {{ share(current.memoryStallPercent) }}</p>
      </details>
    </template>
  </section>
</template>

<style scoped>
.object {
  width: 64px;
  height: 64px;
}
.icon {
  width: 48px;
  height: 48px;
}
.summary,
.item {
  display: flex;
  align-items: center;
  gap: 12px;
  border-radius: var(--r);
  padding: 10px 12px;
}
.summary {
  flex-wrap: wrap;
  background: linear-gradient(
    110deg,
    color-mix(in srgb, var(--action) 12%, transparent),
    color-mix(in srgb, var(--qh-mint) 8%, transparent)
  );
  padding: 16px;
}
.summary .num {
  font: 500 clamp(20px, 3vw, 30px)/1.2 var(--display);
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
.ranking,
.detail,
.family,
.name {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
  min-width: 0;
}
.name {
  gap: 4px;
  flex: 1;
}
h4 {
  font: 500 14px/1.3 var(--display);
}
.item {
  width: 100%;
  text-align: left;
  color: inherit;
  background: color-mix(in srgb, var(--canvas) 60%, transparent);
  font-size: 15px;
}
.item:hover,
.item[aria-expanded='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.item[aria-expanded='true'] :deep(svg) {
  transform: rotate(90deg);
}
.group,
.detail,
.name {
  overflow-wrap: anywhere;
}
.track {
  background: var(--line);
  height: 4px;
  border-radius: 8px;
  overflow: hidden;
}
.track i {
  display: block;
  height: 100%;
  background: linear-gradient(90deg, var(--action), var(--qh-mint));
}
.detail {
  padding: 12px 16px;
  margin: 3px 0;
  background: var(--canvas);
  border-radius: var(--r);
}
.family,
.change {
  padding: 10px;
  background: var(--panel);
  border-radius: var(--r);
}
summary {
  cursor: pointer;
  color: var(--action);
  font-size: 14px;
  font-weight: 500;
}
details p {
  margin-top: 7px;
  font-size: 13px;
}
@container (max-width:430px) {
  .item {
    flex-wrap: wrap;
    gap: 6px;
  }
  .item .name {
    min-width: 45%;
  }
  .item .num {
    margin-inline-start: auto;
  }
}
</style>
