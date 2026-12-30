<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import { bytes } from '@/lib/format';
import { call } from '@/lib/bridge';
import type { CareRepairTask } from '@/bindings/CareRepairTask';
import AppIcon from '@/components/AppIcon.vue';
import CareTasks from '../CareTasks.vue';
import CareHero from '@/components/system-care/CareHero.vue';
import { hasUnsaved, isRunning, jobs, tabs, working } from '@/lib/store';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import { assessCapacity, estimate, freshness, gib, plan, previewReview, stale } from '@/lib/system-care/maintenance/model';
import { waitingWork } from '@/lib/system-care/maintenance/guidance';
import FamilyGuide from './FamilyGuide.vue';
import MaintenanceMonitor from './MaintenanceMonitor.vue';
import ProblemGuide from './ProblemGuide.vue';
import ScreenCleaning from './ScreenCleaning.vue';
import BackgroundMonitor from './BackgroundMonitor.vue';
import ReadinessCheck from './ReadinessCheck.vue';
import { capacityOptions } from '@/lib/system-care/maintenance/readiness';
import { background } from '@/lib/system-care/maintenance/background';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();
const task = ref('');
const warnings = ref<InstanceType<typeof BackgroundMonitor>>();
const tasks = [
  { id: 'family', title: 'Help someone', hint: 'Check one thing at a time. Copy a report without names.', icon: 'doc' },
  { id: 'help', title: 'Solve a problem', hint: 'Find a file, check a save folder or review a slowdown.', icon: 'repair' },
  {
    id: 'repairs',
    title: 'Quick repairs',
    hint: 'Fix previews, icons or a stuck file manager. No administrator rights.',
    icon: 'repair',
  },
  { id: 'monitor', title: 'Get warnings', hint: 'Watch for low space or high CPU use while QuireHut is open.', icon: 'desktop' },
  {
    id: 'ready',
    title: 'Check before starting',
    hint: 'Review your work, storage and power before a long task.',
    icon: 'checklist',
  },
  { id: 'space', title: 'Check space before a job', hint: 'See if an export will fit before you start.', icon: 'folder' },
  {
    id: 'reminders',
    title: 'Remind me while I’m here',
    hint: 'Check temporary space only while this screen is open.',
    icon: 'history',
  },
  { id: 'screen', title: 'Clean the screen', hint: 'Darken this display to see dust and marks.', icon: 'brush' },
] as const;
const snapshot = computed(() => props.context.snapshot);
const now = ref(Date.now());
const checked = ref<number>();
const output = ref<number | ''>('');
const temporary = ref<number | ''>('');
const other = ref<number | ''>(0);
const overlaps = ref(true);
const paused = computed(() => props.context.visible && Array.from(jobs.values()).some((job) => job.state === 'paused'));
const capture = computed(
  () => props.context.visible && tabs.some((t) => t.kind === 'tool' && t.tool === 'capture' && hasUnsaved(t)),
);
const activeWork = computed(() => props.context.visible && (working.value > 0 || tabs.some((tab) => isRunning(tab))));
const unsavedWork = computed(() => props.context.visible && tabs.some((tab) => hasUnsaved(tab)));
const protectedWork = computed(() => activeWork.value || unsavedWork.value);
const expired = computed(() => !!snapshot.value && stale(snapshot.value, now.value));

watch(
  [() => props.context.visible, snapshot],
  ([visible, observation], _, cleanup) => {
    if (!visible) return;
    now.value = Date.now();
    if (observation && !stale(observation, now.value)) {
      const timer = setTimeout(
        () => {
          now.value = Date.now();
        },
        observation.observedAt + freshness - now.value,
      );
      cleanup(() => clearTimeout(timer));
    }
  },
  { immediate: true },
);

watch(
  [
    output,
    temporary,
    other,
    overlaps,
    snapshot,
    () => props.context.revision,
    () => props.context.folder?.grant,
    () => props.context.tabId,
  ],
  () => {
    checked.value = undefined;
  },
);

const queued = computed(() => waitingWork(jobs));
const waitingReading = computed(() => {
  const q = queued.value;
  if (!q.files) return q.limited ? 'Partial queue. See Batch for the remaining work.' : 'No waiting files in this window.';
  if (q.bytes === null) return 'Waiting files found. Their complete size is unknown.';
  const capacity = expired.value || props.context.error || !props.context.folder ? null : snapshot.value?.folder?.free;
  if (capacity == null) return 'Choose the planned output folder to compare its available space.';
  return capacity >= q.bytes
    ? 'There is room for a same-size copy in this folder.'
    : bytes(q.bytes - capacity) + ' more would be needed for a same-size copy here.';
});
const allocations = computed(() => {
  const out = estimate(output.value === '' ? null : output.value);
  const temp = estimate(temporary.value === '' ? null : temporary.value);
  const concurrent = estimate(other.value === '' ? null : other.value);
  return !out || temp === null || concurrent === null ? null : plan(out, temp, concurrent, overlaps.value);
});

const assessment = computed(() =>
  checked.value !== undefined && snapshot.value && allocations.value
    ? assessCapacity(snapshot.value, allocations.value, now.value)
    : null,
);

const alternatives = computed(() =>
  assessment.value && snapshot.value && allocations.value ? capacityOptions(snapshot.value, allocations.value, now.value) : null,
);
function estimateOne() {
  overlaps.value = false;
  void nextTick(check);
}
function review(target: 'space' | 'performance') {
  if (target === 'space') task.value = 'space';
  else emit('request', { type: 'navigate', section: 'performance' });
}
const timing = computed(() =>
  previewReview({
    triggers: [{ kind: 'before-job', at: now.value }],
    now: now.value,
    paused: paused.value,
    protectedWork:
      protectedWork.value || !!snapshot.value?.activeCount || !!snapshot.value?.unsavedCount || !!snapshot.value?.draftCount,
    deviceMissing: !!props.context.folder && !!snapshot.value && !snapshot.value.folder,
    access: !snapshot.value || expired.value || !!props.context.error ? 'unknown' : undefined,
  }),
);
const poolNames = { shared: 'Shared space', output: 'Output folder', temporary: 'Temporary folder' };

const free = computed(() => {
  const reading = snapshot.value;
  return !reading || expired.value || reading.scratchMissing ? null : reading.scratchFree;
});
const repairs = ref<CareRepairTask[]>([]);
const repairBusy = ref('');
const repairMessage = ref('');
const repairAsk = ref('');
watch(task, async (next) => {
  if (next === 'repairs' && !repairs.value.length) {
    try {
      repairs.value = await call('careRepairs');
    } catch {
      repairMessage.value = 'Could not load repair tasks.';
    }
  }
});
async function runRepair({ id, warning }: CareRepairTask, confirmed = false) {
  if (repairBusy.value) return;
  if (warning && !confirmed) {
    repairAsk.value = id;
    return;
  }
  repairAsk.value = '';
  repairBusy.value = id;
  repairMessage.value = '';
  try {
    const res = await call('careRunRepair', { id, confirmed });
    repairMessage.value = res.message;
  } catch {
    repairMessage.value = 'Could not run this repair right now.';
  } finally {
    repairBusy.value = '';
  }
}

function check() {
  if (!props.context.visible || props.context.busy || !allocations.value || !snapshot.value) return;
  now.value = checked.value = Date.now();
}
</script>

<template>
  <div class="care-panel" data-testid="sc-maintenance-panel">
    <CareHero
      v-if="!task"
      kind="maintenance"
      title="What needs attention?"
      :subtitle="
        background?.running
          ? 'QuireHut is watching for problems while the app is open.'
          : 'Find help with saving, search, backups and slowdowns.'
      "
      :value="free === null ? '—' : bytes(free)"
      caption="Free for temporary files"
    >
      <button class="btn primary" type="button" data-testid="sc-find-help" @click="task = 'help'">
        <AppIcon name="repair" :size="17" />Solve a problem
      </button>
      <button type="button" class="btn" data-testid="sc-maintenance-repairs" @click="task = 'repairs'">
        <AppIcon name="repair" :size="17" />Quick repairs
      </button>
      <button type="button" class="btn" data-testid="sc-maintenance-warnings" @click="task = 'monitor'">
        <AppIcon name="desktop" :size="17" />{{ background?.running ? 'Manage warnings' : 'Set up warnings' }}
      </button>
    </CareHero>
    <section v-if="task === 'repairs'" class="care-card" data-testid="sc-repairs-panel">
      <div class="care-actions">
        <h3 class="grow">Quick repairs</h3>
        <button type="button" class="btn quiet" @click="task = ''">Back</button>
      </div>
      <p class="hint">None of these needs an administrator or changes your documents.</p>
      <p v-if="repairMessage" role="status" class="note">{{ repairMessage }}</p>
      <ul class="care-list">
        <li v-for="item in repairs" :key="item.id">
          <div class="grow">
            <strong>{{ item.title }}</strong>
            <p class="hint">{{ item.description }}</p>
          </div>
          <div v-if="repairAsk === item.id" role="alert">
            <p>{{ item.warning }}</p>
            <div class="care-actions">
              <button type="button" class="btn danger" data-testid="sc-repair-confirm" @click="runRepair(item, true)">
                Continue
              </button>
              <button type="button" class="btn" @click="repairAsk = ''">Cancel</button>
            </div>
          </div>
          <button
            v-else
            type="button"
            class="btn"
            :data-testid="'sc-repair-' + item.id"
            :aria-label="item.title"
            :disabled="!!repairBusy"
            @click="runRepair(item)"
          >
            {{ repairBusy === item.id ? 'Running…' : 'Run' }}
          </button>
        </li>
      </ul>
    </section>
    <p
      v-if="!task && (background?.error || background?.lowSpace || background?.homeLowSpace || background?.highCpu)"
      class="note warn"
      role="status"
    >
      {{
        background.error
          ? 'Background checks stopped. Check your warning settings.'
          : [
              background.lowSpace ? 'Low temporary space' : '',
              background.homeLowSpace ? 'Low space on your home drive' : '',
              background.highCpu ? 'High CPU use' : '',
            ]
              .filter(Boolean)
              .join(' · ')
      }}
    </p>
    <CareTasks :guided-task="context.guidedTask" v-model="task" section="Maintenance" :items="tasks" :disabled="warnings?.busy" />
    <FamilyGuide
      v-if="task === 'family' && context.visible"
      :key="context.tabId + ':' + context.revision"
      :snapshot="expired || context.error ? null : snapshot"
      :busy="context.busy"
      @refresh="emit('request', { type: 'refresh' })"
    />
    <ProblemGuide
      v-if="task === 'help'"
      :context="context"
      :expired="expired"
      @request="emit('request', $event)"
      @space="task = 'space'"
    />
    <ScreenCleaning v-if="task === 'screen'" :visible="context.visible" />
    <BackgroundMonitor ref="warnings" v-if="task === 'monitor'" :visible="context.visible" @review="review" />
    <ReadinessCheck
      v-if="task === 'ready'"
      :snapshot="expired || context.error ? null : snapshot"
      :busy="context.busy"
      :work="{ capture, paused, busy: activeWork, unsaved: unsavedWork }"
      @review="review"
      @refresh="emit('request', { type: 'refresh' })"
    />
    <section v-if="task === 'space'" class="care-card" data-testid="sc-waiting-export">
      <h3>Will it fit?</h3>
      <p v-if="queued.files">
        {{ queued.limited ? 'At least ' : '' }}{{ queued.files }} waiting{{
          queued.bytes === null ? '' : ' · ' + bytes(queued.bytes) + ' of source files'
        }}
      </p>
      <p role="status">{{ waitingReading }}</p>
      <p v-if="queued.files" class="hint">
        Export size and extra workspace depend on the result. The estimate below lets you try different sizes.
      </p>
    </section>
    <div v-show="task === 'space'" class="care-actions">
      <button
        type="button"
        class="btn"
        :disabled="context.busy || !context.visible"
        @click="emit('request', { type: 'choose-folder' })"
      >
        <AppIcon name="folder" :size="17" />{{ context.folder ? 'Change output folder' : 'Choose output folder' }}
      </button>
      <span class="hint grow">{{
        context.folder
          ? 'Using the selected folder for this estimate.'
          : 'Choose where you’ll save your file to check that drive too.'
      }}</span>
      <button type="button" class="btn quiet" @click="emit('request', { type: 'navigate', section: 'storage' })">
        <AppIcon name="layers" :size="16" />Review storage
      </button>
    </div>
    <div v-show="task === 'space'" class="care-grid">
      <form class="care-card" @submit.prevent="check">
        <div class="row">
          <AppIcon name="sliders" :size="18" />
          <h3>Plan an export</h3>
        </div>
        <div class="inputs">
          <label class="field"
            ><span class="label">Finished file size</span>
            <span class="unit"
              ><input
                v-model="output"
                placeholder="Size"
                required
                type="number"
                min="0"
                step="any"
                class="input num"
                inputmode="decimal"
                data-testid="sc-maintenance-output"
              /><span>GiB</span></span
            >
          </label>
          <label class="field"
            ><span class="label">Extra space while working</span>
            <span class="unit"
              ><input
                v-model="temporary"
                placeholder="0 if none"
                required
                type="number"
                min="0"
                step="any"
                class="input num"
                inputmode="decimal"
                data-testid="sc-maintenance-temporary"
              /><span>GiB</span></span
            >
          </label>
        </div>
        <label class="field"
          ><span class="label">Other files being saved to this drive</span>
          <span class="unit"
            ><input
              v-model="other"
              type="number"
              required
              min="0"
              step="any"
              class="input num"
              inputmode="decimal"
              data-testid="sc-maintenance-other"
            /><span>GiB</span></span
          >
        </label>
        <label v-if="other" class="row"
          ><input type="checkbox" v-model="overlaps" data-testid="sc-maintenance-overlap" />
          Saving at the same time
        </label>
        <p v-if="output !== '' && output <= 0" class="hint">Enter a positive output size.</p>
        <div class="care-actions">
          <button
            type="submit"
            class="btn primary"
            data-testid="sc-maintenance-check"
            :disabled="!allocations || context.busy || !context.visible || !snapshot || expired"
          >
            <AppIcon name="check" :size="16" />Check space
          </button>
          <span class="hint">Estimate only</span>
        </div>
      </form>

      <section class="care-card" role="status" data-testid="sc-maintenance-result">
        <div class="row">
          <AppIcon name="layers" :size="18" />
          <h3 class="grow">{{ assessment ? 'Space at peak' : 'Available space' }}</h3>
          <span v-if="expired" class="badge warn">Stale reading</span>
          <span v-else-if="assessment" class="badge" :class="{ warn: assessment.incomplete }">{{
            assessment.incomplete ? 'Partial estimate' : 'Estimate'
          }}</span>
        </div>
        <p v-if="context.busy" class="muted">Checking this workspace…</p>
        <p v-else-if="expired">Refresh to check free space again.</p>
        <p v-else-if="!snapshot">No readings. Refresh to try again.</p>
        <template v-else>
          <template v-if="assessment">
            <p v-if="assessment.shortfall" class="care-value shortage">{{ gib(assessment.shortfall) }} short</p>
            <p v-else-if="assessment.shortfall === null" class="care-value">More information needed</p>
            <p v-else class="care-value">Within measured space</p>
            <ul class="care-list">
              <li v-for="p in assessment.pools" :key="p.name">
                <span class="grow">{{ poolNames[p.name] }}</span>
                <span class="num">{{ gib(p.needed) }} needed · {{ gib(p.available) }} free</span>
                <span
                  v-if="p.available !== null && p.needed !== null"
                  class="meter"
                  aria-hidden="true"
                  :class="{ over: p.shortfall }"
                  data-testid="sc-maintenance-meter"
                >
                  <i :style="{ width: (100 * Math.min(p.needed, p.available)) / Math.max(1, p.needed, p.available) + '%' }" />
                </span>
                <strong v-if="p.shortfall" class="shortage">{{ gib(p.shortfall) }} short</strong>
              </li>
            </ul>
            <p v-if="assessment.uncertain && snapshot.folder" class="note warn">
              The folders may share space.
              {{
                assessment.ifShared
                  ? 'If shared, the estimate is ' + gib(assessment.ifShared) + ' short.'
                  : 'Confirm the drives before starting.'
              }}
            </p>
            <p v-if="other && !overlaps">Only the first job is included. Refresh after it finishes.</p>
            <p v-else-if="other && assessment.shortfall">Try one job at a time. Refresh after saving the first output.</p>
            <div v-if="assessment.shortfall" class="care-actions">
              <button
                type="button"
                class="btn"
                data-testid="sc-short-recovery"
                :disabled="!context.visible || context.busy"
                @click="emit('request', { type: 'navigate', section: 'cleanup', task: 'recovery' })"
              >
                <AppIcon name="history" :size="16" />Review Recovery
              </button>
              <p class="hint grow">
                Only permanent removal of eligible caches can free space here. Check the drive again afterwards.
              </p>
            </div>
            <div v-if="alternatives" class="care-note">
              <p class="row"><AppIcon name="compare" :size="17" />Compare options</p>
              <p v-if="alternatives.remaining !== null" data-testid="sc-alone-estimate">
                {{
                  alternatives.remaining
                    ? 'First job alone · ' + gib(alternatives.remaining) + ' short'
                    : 'The first job alone fits the measured space.'
                }}
              </p>
              <p>{{ alternatives.move }}</p>
              <div class="care-actions">
                <button
                  v-if="alternatives.remaining !== null"
                  type="button"
                  class="btn"
                  data-testid="sc-alone"
                  @click="estimateOne"
                >
                  Estimate one job
                </button>
                <button type="button" class="btn" @click="emit('request', { type: 'choose-folder' })">
                  Check another folder
                </button>
              </div>
            </div>

            <p class="hint">Checked {{ new Date(checked!).toLocaleTimeString() }} · No space reserved.</p>
          </template>
          <div v-else class="resources">
            <div class="resource">
              <AppIcon name="folder" :size="22" />
              <div>
                <p class="hint">Output folder</p>
                <strong class="num">{{ snapshot.folder ? gib(snapshot.folder.free) : 'Choose a folder' }}</strong>
              </div>
            </div>
            <div class="resource">
              <AppIcon name="layers" :size="22" />
              <div>
                <p class="hint">Temporary folder</p>
                <strong class="num">{{ free === null ? 'Unknown' : bytes(free) + ' · ' + gib(free) }}</strong>
              </div>
            </div>
          </div>
          <p v-if="!snapshot.folder && assessment" class="care-note">Choose the output folder to include its free space.</p>
          <p v-else-if="snapshot.folder?.free === null" class="note warn">Check access to the output drive.</p>
          <p v-if="snapshot.scratchMissing || snapshot.scratchFree === null" class="note warn">
            Check the temporary folder in Settings → Privacy, then refresh.
          </p>
          <p v-if="snapshot.activeCount" class="hint">Include unfinished jobs that overlap.</p>
        </template>
        <details>
          <summary>How to estimate space</summary>
          <p class="hint">
            Enter the largest sizes you expect. A GiB is about 1.07 GB. Leave extra room and check you can save in the folder.
          </p>
        </details>
      </section>
    </div>

    <div v-show="task === 'reminders'" class="care-grid">
      <div v-if="background?.running" class="care-card">
        <h3>Background checks are already on</h3>
        <p>Turn them off first to use reminders only on this screen.</p>
        <div>
          <button type="button" class="btn" @click="task = 'monitor'">
            <AppIcon name="desktop" :size="17" />Manage warnings
          </button>
        </div>
      </div>
      <MaintenanceMonitor
        v-if="!background?.running"
        :context="{ ...context, visible: context.visible && task === 'reminders' }"
        :paused="paused"
        :capture="capture"
        :protected-work="protectedWork"
      />
      <section class="care-card">
        <div class="care-actions">
          <AppIcon name="checklist" :size="18" />
          <h3 class="grow">When can I run a check?</h3>
          <span class="badge timing" :class="{ warn: timing.state === 'deferred' }" data-testid="sc-maintenance-timing">{{
            timing.state
          }}</span>
        </div>
        <dl class="counts" v-if="snapshot && !expired">
          <div>
            <dt>Unfinished</dt>
            <dd class="num">{{ snapshot.activeCount }}</dd>
          </div>
          <div>
            <dt>Unsaved</dt>
            <dd class="num">{{ snapshot.unsavedCount }}</dd>
          </div>
          <div>
            <dt>Drafts</dt>
            <dd class="num">{{ snapshot.draftCount }}</dd>
          </div>
        </dl>
        <p v-if="capture" class="note warn">Save the current capture first.</p>
        <p v-if="timing.reason && !capture">{{ timing.reason }}</p>

        <details>
          <summary>What can I recover?</summary>
          <p>Save drafts before quitting. Check Home and Recent captures after an interruption.</p>
          <p class="hint">
            A finished copy, checked contents and a successful test restore are separate results. This review cannot verify a
            backup.
          </p>
        </details>
        <div class="care-actions">
          <button type="button" class="btn" @click="emit('request', { type: 'navigate', section: 'performance' })">
            <AppIcon name="batch" :size="16" />Check jobs
          </button>
          <button type="button" class="btn quiet" @click="emit('request', { type: 'navigate', section: 'cleanup' })">
            <AppIcon name="shield" :size="16" />Protected work
          </button>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.resources {
  display: grid;
  gap: 10px;
}
.resource {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 12px;
  border-radius: var(--r);
  background: var(--tint);
}
.care-card > .row > svg,
.care-card > .care-actions > svg,
.resource svg {
  color: var(--action);
}
.resource strong {
  font: 500 17px/1.3 var(--display);
  color: var(--tint-ink);
}
.counts {
  display: grid;
  gap: 8px;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  margin: 0;
}
.counts dt {
  font-size: 12px;
  color: var(--muted);
}
.counts dd {
  margin: 3px 0 0;
  font: 500 18px/1.3 var(--display);
}
.meter {
  display: block;
  width: 100%;
  height: 10px;
  border-radius: 99px;
  overflow: hidden;
  background: var(--line);
}
.meter.over {
  background: repeating-linear-gradient(120deg, var(--qh-amber) 0 4px, var(--warn-tint) 4px 7px);
}
.meter i {
  display: block;
  height: 100%;
  background: linear-gradient(90deg, var(--qh-forest), var(--qh-mint));
}
.inputs {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(130px, 100%), 1fr));
  align-items: end;
  gap: 10px;
}
.input,
.unit {
  min-width: 0;
}
.shortage {
  color: var(--warn);
}
.timing {
  text-transform: capitalize;
}
summary {
  font-size: 13px;
  font-weight: 500;
  color: var(--action);
  cursor: pointer;
}
details[open] > * + * {
  margin-top: 8px;
}
</style>
