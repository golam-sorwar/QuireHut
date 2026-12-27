<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { transfers } from '@/lib/transfers';
import { busyMatches } from '@/lib/system-care/performance/moments';
import CareIcon from '../CareIcon.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { hasUnsaved, isRunning, jobs, savingSettings, tabs, working } from '@/lib/store';
import { forgetAll } from '@/lib/tiles';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import {
  explanation,
  fileLimit,
  firstWaiting,
  jobLimit,
  observe,
  pauseNote,
  readings,
  reviewQueue,
  seconds,
  type Timeline,
} from '@/lib/system-care/performance/model';
import CareHero from '../CareHero.vue';
import CareTasks from '../CareTasks.vue';
import PerformanceMonitor from './PerformanceMonitor.vue';
import FileUse from './FileUse.vue';
import RunningApps from './RunningApps.vue';
import SpeedChoice from './SpeedChoice.vue';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();

const task = ref('');
const lookup = ref('');
const matching = computed(() =>
  props.context.visible && task.value === 'using' ? busyMatches(lookup.value, jobs, transfers) : null,
);
watch([task, () => props.context.visible], () => {
  lookup.value = '';
});
const tasks = [
  { id: 'moments', title: 'It was slow just now', hint: 'See the last readings and compare what changed.', icon: 'history' },
  { id: 'using', title: 'What is using this?', hint: 'Check which apps have a file open.', icon: 'folder' },
  { id: 'activity', title: 'See what’s busy', hint: 'Check CPU use and find out why a job is waiting.', icon: 'desktop' },
  { id: 'processes', title: 'Running apps', hint: 'Compare CPU and memory use across apps and helpers.', icon: 'apps' },
  {
    id: 'protect',
    title: 'Protect my work',
    hint: 'Try a job speed during a call, edit or export. Compare and undo.',
    icon: 'shield',
  },
  { id: 'speed', title: 'Adjust job speed', hint: 'Make QuireHut quieter or let it work faster.', icon: 'sliders' },
  { id: 'previews', title: 'Free unused previews', hint: 'Release memory without changing your files.', icon: 'image' },
] as const;
const monitor = ref<InstanceType<typeof PerformanceMonitor>>();
async function startCheck() {
  if (!props.context.visible || props.context.busy) return;
  task.value = 'activity';
  await nextTick();
  monitor.value?.begin();
}
const opening = computed(() => {
  const snapshot = props.context.snapshot;
  if (!snapshot) return 'Check processor, memory and space while you work.';
  if (snapshot.scratchMissing || snapshot.scratchFree === 0)
    return 'Temporary storage is missing or full. Check space before starting work.';
  if (queue.value.queued) return 'Some files are waiting. Check what’s holding them up.';
  if (snapshot.freeMemoryMiB !== null && snapshot.freeMemoryMiB < 512)
    return 'Available memory is low. Review idle previews before starting more work.';
  if (snapshot.activeCount > 0) return 'QuireHut has work in progress. Compare readings during a slowdown.';
  return 'Check processor, memory and space while you work.';
});
const sensors = [
  { icon: 'layers', queue: false },
  { icon: 'grid', queue: false },
  { icon: 'batch', queue: true },
  { icon: 'video', queue: true },
  { icon: 'history', queue: true },
  { icon: 'desktop', queue: false },
] as const;
const noReservations = computed(() => {
  const sample = props.context.snapshot;
  return sample?.reservedMemoryMiB === 0 && sample.encoderSlots === 0 && sample.activeCount === 0;
});
const showQueue = ref(false);
const queue = computed(() => reviewQueue(props.context.visible ? jobs : new Map()));
const chosen = ref<{ id: string; index: number }>();
const selected = computed(() => {
  const files = queue.value.files;
  return (
    files.find((f) => f.id === chosen.value?.id && f.index === chosen.value?.index) ??
    files.find((f) => f.phase === 'Waiting') ??
    files.find((f) => f.active || f.phase === 'Held' || f.phase === 'Paused before start') ??
    files.at(-1)
  );
});
// A pause belongs to one whole job. Never retarget an open confirmation when the selection changes.
const pauseTarget = computed(() => {
  const file = selected.value;
  if (!file || queue.value.partial || task.value !== 'activity' || props.context.busy || !props.context.visible) return;
  const job = jobs.get(file.id);
  if (!job || job.job !== file.id || !['queued', 'running', 'paused'].includes(job.state)) return;
  const on = job.state !== 'paused';
  return {
    id: file.id,
    label: 'Job ' + file.job + ' · ' + plural(job.items.length, 'file'),
    on,
    key: JSON.stringify([
      props.context.tabId,
      props.context.revision,
      file.id,
      file.job,
      file.index,
      job.state,
      job.items.length,
    ]),
  };
});
const review = ref<string>();
const updating = ref(false);
const updateMessage = ref('');
watch(
  () => pauseTarget.value?.key,
  () => {
    review.value = undefined;
    updateMessage.value = '';
  },
  { flush: 'sync' },
);
async function confirmPause() {
  const target = pauseTarget.value;
  if (!target || updating.value || document.hidden || target.key !== review.value) return;
  review.value = undefined;
  updating.value = true;
  updateMessage.value = '';
  try {
    await call('pause', { job: target.id, on: target.on });
    if (target.key === pauseTarget.value?.key) updateMessage.value = 'Request sent. Check the job status.';
  } catch {
    if (target.key === pauseTarget.value?.key) updateMessage.value = 'Couldn’t change the job. Check its status in Batch.';
  } finally {
    updating.value = false;
  }
}
function choose(event: Event) {
  const file = queue.value.files[Number((event.target as HTMLSelectElement).value)];
  if (file) chosen.value = { id: file.id, index: file.index };
}

const timeline = shallowRef<Timeline | null>(null);
const check = ref(0);
const order = shallowRef<{ ids: string[]; checked: string }>();
const reading = ref(false);
const first = computed(() => (order.value ? firstWaiting(queue.value, order.value.ids) : null));
const releasing = ref(false);
const result = ref('');
const idle = computed(
  () =>
    props.context.visible &&
    task.value === 'previews' &&
    !props.context.busy &&
    !props.context.snapshot?.activeCount &&
    !working.value &&
    !tabs.some((tab) => isRunning(tab) || (tab.kind === 'tool' && tab.tool === 'capture' && hasUnsaved(tab))),
);

async function release() {
  if (!idle.value || releasing.value || document.hidden) return;
  const { tabId, revision } = props.context;
  releasing.value = true;
  result.value = '';
  try {
    await call('releaseMemory');
    forgetAll();
    result.value = 'Idle previews released. They’ll reload when needed.';
  } catch {
    result.value = 'Could not release previews. Try again.';
  } finally {
    releasing.value = false;
    if (!props.context.visible || tabId !== props.context.tabId || revision !== props.context.revision) result.value = '';
  }
}

watch(
  [() => props.context.visible, () => props.context.revision, () => props.context.tabId],
  () => {
    chosen.value = undefined;
    timeline.value = null;
    result.value = '';
  },
  { flush: 'sync' },
);

watch(
  [selected, () => props.context.revision, () => props.context.tabId],
  ([file], [before]) => {
    if (!file) {
      timeline.value = null;
      chosen.value = undefined;
      return;
    }
    if (chosen.value?.id !== file.id || chosen.value?.index !== file.index) chosen.value = { id: file.id, index: file.index };
    if (
      timeline.value &&
      before &&
      file.id === before.id &&
      file.index === before.index &&
      file.phase === before.phase &&
      file.step === before.step &&
      file.seconds === before.seconds
    )
      return;
    timeline.value = observe(timeline.value, file, performance.now());
  },
  { immediate: true },
);

// Read once when work enters the queue or on request. Progress updates never poll the broker.
watch(
  [() => queue.value.waiting.size > 0 && !queue.value.partial, () => props.context.revision, () => props.context.tabId, check],
  async ([waiting], _, onCleanup) => {
    let current = true;
    onCleanup(() => {
      current = false;
    });
    order.value = undefined;
    reading.value = waiting;
    if (!waiting) return;
    try {
      const ids = await call('queueOrder');
      if (current && ids.length <= jobLimit) order.value = { ids, checked: new Date().toLocaleTimeString() };
    } catch {
      // The window's own progress remains useful when the queue cannot be read.
    } finally {
      if (current) reading.value = false;
    }
  },
  { immediate: true },
);
</script>

<template>
  <div class="care-panel" data-testid="sc-performance-panel">
    <CareHero
      v-if="!task"
      kind="performance"
      title="Performance"
      :subtitle="opening"
      :value="context.snapshot?.activeCount ?? '—'"
      caption="Unfinished QuireHut jobs"
    >
      <button
        type="button"
        class="btn primary"
        data-testid="sc-performance-start"
        :disabled="context.busy || !context.visible"
        @click="startCheck"
      >
        <AppIcon name="play" :size="17" />Check performance
      </button>
    </CareHero>
    <CareTasks
      :guided-task="context.guidedTask"
      v-model="task"
      section="Performance"
      :items="tasks"
      :disabled="releasing || ((task === 'speed' || task === 'protect') && !!savingSettings)"
    />
    <section v-if="task === 'using'" class="care-card">
      <FileUse
        v-if="context.visible"
        :key="context.tabId + ':' + context.revision"
        :platform="context.snapshot?.platform"
        :busy="context.busy"
      />
      <h3>Search QuireHut work by name</h3>
      <div class="care-actions">
        <CareIcon name="folder" class="object" />
        <label class="grow"
          >File or folder name
          <input
            v-model="lookup"
            class="input"
            type="search"
            autocomplete="off"
            placeholder="Exact name only"
            maxlength="255"
            data-testid="sc-busy-name"
          />
        </label>
      </div>
      <template v-if="matching">
        <h3 role="status">
          {{ matching.labels.length ? 'QuireHut is working with a matching name' : 'No matching names in the work checked' }}
        </h3>
        <p v-for="item in matching.labels" :key="item">{{ item }}</p>
        <p v-if="matching.partial">Only part of the list could be checked.</p>
      </template>
      <p v-else-if="lookup" class="hint">Enter only the name as it appears on your computer.</p>
      <p class="hint">Names can repeat. This search checks active QuireHut jobs and transfers only.</p>
      <div v-if="matching?.labels.length" class="care-actions">
        <button type="button" class="btn" @click="task = 'activity'">Review activity</button>
      </div>
    </section>
    <RunningApps
      v-if="task === 'processes'"
      :context="context"
      @startup="emit('request', { type: 'inventory', kind: 'startup' })"
    />
    <div v-show="task === 'activity' || task === 'moments'" class="activity">
      <PerformanceMonitor
        ref="monitor"
        :moments="task === 'moments'"
        :context="{ ...context, visible: context.visible && (task === 'activity' || task === 'moments') }"
        :waiting="queue.partial ? null : queue.queued"
        @review="
          (target) => (target === 'maintenance' ? emit('request', { type: 'navigate', section: 'maintenance' }) : (task = target))
        "
      >
        <button
          type="button"
          class="btn"
          data-testid="sc-performance-storage"
          @click="emit('request', { type: 'navigate', section: 'storage' })"
        >
          <AppIcon name="folder" :size="16" />Check storage
        </button>
      </PerformanceMonitor>

      <section v-if="selected" class="care-card">
        <div class="care-actions">
          <AppIcon name="batch" :size="18" />
          <h3 class="grow">Job activity</h3>
          <button
            v-if="queue.waiting.size && !queue.partial"
            type="button"
            class="btn"
            :disabled="reading || !context.visible"
            data-testid="sc-performance-order"
            @click="check++"
          >
            <AppIcon name="retry" :size="16" />{{ reading ? 'Checking order…' : 'Check queue order' }}
          </button>
        </div>

        <div class="care-actions">
          <select
            class="select"
            aria-label="Job and file"
            :value="queue.files.indexOf(selected)"
            data-testid="sc-performance-file"
            @change="choose"
          >
            <option v-for="(file, index) in queue.files" :key="index" :value="index">{{ file.label }} · {{ file.phase }}</option>
          </select>
          <span class="muted num"
            >{{ queue.queued }} waiting · {{ queue.running }} active · {{ queue.stopped + queue.held }} paused</span
          >
        </div>
        <p v-if="queue.partial" class="note warn">
          Partial list. Showing up to {{ jobLimit }} jobs and {{ fileLimit }} files. Queue order is unavailable.
        </p>
        <p class="care-note" role="status" data-testid="sc-performance-diagnosis">
          {{ explanation(selected, first, queue.paused.has(selected.id)) }}
        </p>
        <p v-if="selected.step" class="num">{{ selected.step }}</p>
        <div v-if="pauseTarget" class="care-actions">
          <span class="hint grow">{{ pauseTarget.label }}</span>
          <button
            type="button"
            class="btn"
            :disabled="updating"
            data-testid="sc-job-review"
            :aria-expanded="!!review"
            @click="review = review ? undefined : pauseTarget.key"
          >
            <AppIcon :name="pauseTarget.on ? 'pause' : 'play'" :size="16" />{{
              pauseTarget.on ? 'Review pause' : 'Review resume'
            }}
          </button>
        </div>
        <div v-if="pauseTarget && review === pauseTarget.key" class="care-note">
          <p>{{ pauseTarget.on ? 'Pause the whole job?' : 'Resume the whole job?' }} {{ pauseTarget.label }}</p>
          <p class="hint">
            {{
              pauseTarget.on
                ? pauseNote(context.snapshot?.platform)
                : 'Files can start as soon as space and workers are available.'
            }}
          </p>
          <div class="care-actions">
            <button type="button" class="btn" @click="review = undefined">Cancel</button>
            <button type="button" class="btn primary" data-testid="sc-job-confirm" :disabled="updating" @click="confirmPause">
              {{ pauseTarget.on ? 'Pause job' : 'Resume job' }}
            </button>
          </div>
        </div>
        <p v-if="updateMessage" role="status" class="hint">{{ updateMessage }}</p>
        <p v-if="queue.waiting.size && !queue.partial" class="hint">
          <template v-if="reading">Reading the order of waiting jobs…</template>
          <template v-else-if="first !== null">{{ order?.checked }} · Job {{ first }} is first among unpaused jobs.</template>
          <template v-else>Queue order unavailable. Check again.</template>
        </p>
        <p v-if="queue.held && selected.phase !== 'Held'" class="hint">
          {{ plural(queue.held, 'held worker') }} · Reservations stay in place.
        </p>

        <details v-if="timeline">
          <summary>Show job stages</summary>
          <ol class="stages num" aria-label="Recent stages for this file">
            <li v-for="(change, i) in timeline.changes" :key="i">
              <span class="hint">{{ change.elapsed ? '+' + seconds(change.elapsed) : 'First seen' }}</span>
              <strong>{{ change.phase }}</strong>
            </li>
          </ol>
          <details>
            <summary>Timing details</summary>
            <p v-if="queue.running > 1" class="hint">
              Work overlaps across {{ queue.running }} files. Combined worker time can exceed elapsed time.
            </p>
            <p class="hint">
              <template v-if="timeline.latest > timeline.start"
                >{{ seconds((timeline.latest - timeline.start) / 1000) }} elapsed from first to latest update.</template
              >
              Up to eight stages since selection. Earlier or brief steps may be missing.
              <template v-if="queue.workerSeconds !== null"
                >Combined worker time for {{ plural(queue.timed, 'file') }} is {{ seconds(queue.workerSeconds) }}, including work
                before this view and excluding pauses.</template
              >
              <template v-else>Worker time is unavailable.</template>
            </p>
          </details>
        </details>
      </section>
      <details class="care-card">
        <summary>More system readings</summary>
        <div class="care-actions">
          <AppIcon name="desktop" :size="18" />
          <h3 class="grow">System readings</h3>
          <span class="hint num" v-if="context.snapshot">{{ new Date(context.snapshot.observedAt).toLocaleTimeString() }}</span>
        </div>
        <div v-if="context.snapshot" class="readings">
          <dl
            v-for="(item, index) in readings(context.snapshot)"
            v-show="!noReservations || showQueue || !sensors[index]?.queue"
            :key="item.label"
          >
            <dt class="hint"><AppIcon :name="sensors[index]?.icon ?? 'info'" :size="16" />{{ item.label }}</dt>
            <dd class="num">{{ item.value }}</dd>
          </dl>
          <button v-if="noReservations" type="button" class="queue" :aria-expanded="showQueue" @click="showQueue = !showQueue">
            <span class="hint"><AppIcon name="batch" :size="16" />Queue details</span>
            <span>None reserved <AppIcon name="chevron" :size="15" /></span>
          </button>
        </div>
        <p v-else class="hint">
          {{ context.busy ? 'Reading system details…' : 'System details unavailable. Refresh to try again.' }}
        </p>
      </details>
    </div>
    <section v-show="task === 'previews'" class="care-card">
      <div class="row">
        <AppIcon name="image" :size="18" />
        <h3>Unused previews</h3>
      </div>
      <p>Free memory used by old previews. Your files and unsaved changes stay in place.</p>
      <div class="care-actions release">
        <button
          type="button"
          class="btn primary"
          :disabled="!idle || releasing"
          data-testid="sc-performance-release"
          @click="release"
        >
          <AppIcon name="image" :size="16" />{{ releasing ? 'Releasing…' : 'Release previews' }}
        </button>
        <span role="status" class="hint" data-testid="sc-performance-release-status">
          {{ !idle ? 'Save captures or finish active work, then refresh.' : result || 'Previews reload when needed.' }}
        </span>
      </div>
    </section>
    <SpeedChoice
      v-show="task === 'speed' || task === 'protect'"
      :enabled="(task === 'speed' || task === 'protect') && context.visible && !context.busy"
      :guide="task === 'protect' ? context : undefined"
      :waiting="queue.partial ? null : queue.queued"
    >
      <div class="row hint" v-if="!selected">
        <AppIcon name="batch" :size="17" />{{
          context.snapshot?.activeCount ? 'No job details here. Check Batch.' : 'No job details in this window'
        }}
      </div>
      <details>
        <summary>Scheduling and pauses</summary>
        <p v-if="context.snapshot?.platform === 'macos'" class="hint">
          Available memory estimates free and inactive pages. Automatic uses processor capacity and installed memory, even on
          battery.
        </p>
        <p v-else-if="context.snapshot?.onBattery === true" class="hint">Automatic starts one file at a time on battery.</p>
        <p class="hint">The first unpaused file can run alone. Change the order in Batch.</p>
        <p class="hint">{{ pauseNote(context.snapshot?.platform) }}</p>
        <p class="hint">Estimates include held workers. Actual memory use can differ.</p>
      </details>
    </SpeedChoice>
  </div>
</template>

<style scoped>
.object {
  width: 58px;
  height: 58px;
}
label.grow input {
  display: block;
  width: 100%;
  margin-top: 8px;
}
.activity {
  display: grid;
  gap: 14px;
  grid-template-columns: minmax(0, 1fr);
}

.care-card > .care-actions > svg,
.row.hint > svg {
  color: var(--action);
}
.release {
  padding-top: 12px;
  border-top: 1px solid var(--line);
}
.release .hint {
  flex: 1 1 130px;
}
.readings {
  display: grid;
  gap: 8px;
  grid-template-columns: repeat(auto-fit, minmax(min(158px, 100%), 1fr));
}
.readings dl,
.queue {
  margin: 0;
  padding: 10px 12px;
  background: var(--canvas);
  border-radius: var(--r);
  text-align: left;
}
.readings svg {
  color: var(--action);
}
.readings dd,
.queue span:last-child {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin: 5px 0 0;
  color: var(--ink);
  font: 500 16px/1.2 var(--display);
}
.queue:hover,
.queue[aria-expanded='true'] {
  background: var(--tint);
}
.queue[aria-expanded='true'] span:last-child svg {
  transform: rotate(90deg);
}
summary {
  color: var(--action);
  font-weight: 500;
  font-size: 13px;
  cursor: pointer;
}
details p {
  margin-top: 6px;
}
.select {
  max-width: 340px;
  min-width: 0;
}
.stages {
  display: flex;
  flex-wrap: wrap;
  gap: 12px 0;
}
.stages li {
  position: relative;
  display: grid;
  padding: 10px 18px 0 0;
  border-top: 2px solid var(--line);
  font-size: 13px;
}
.stages strong {
  font-weight: 500;
}
.stages li::before {
  content: '';
  position: absolute;
  top: -5px;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--line-strong);
}
.stages li:last-child {
  color: var(--action);
  border-color: var(--action);
}
.stages li:last-child::before {
  background: var(--action);
}
</style>
