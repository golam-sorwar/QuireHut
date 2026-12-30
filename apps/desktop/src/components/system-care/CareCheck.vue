<script setup lang="ts">
import { behindCount } from '@/lib/system-care/apps/behind';
import { hiddenHeadline } from '@/lib/system-care/storage/hidden';
import { computed, ref, watch, nextTick } from 'vue';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import { useCareRun } from '@/lib/system-care/careRun';
import { keyFor, protectedSource, total, type Card, type PlanKind } from '@/lib/system-care/check';
import { saveSettings, savingSettings, settings } from '@/lib/store';
import { bytes, exact, plural } from '@/lib/format';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import RoomScene from './RoomScene.vue';
import CareIcon from './CareIcon.vue';
import { call } from '@/lib/bridge';
import { acceptMonitor, background } from '@/lib/system-care/maintenance/background';
import { browserCheck, waitingCaches, spaceLevel, warningLimit } from '@/lib/system-care/coverage';
import IdleQuestion from './cleanup/IdleQuestion.vue';
import { openNotes, openPrograms } from '@/lib/system-care/cleanup/idle';
import CacheCoverage from './cleanup/CacheCoverage.vue';
import { rooms, scene, steps, speed, hero, appCount, appLabel } from '@/lib/system-care/scenes';
import { useCarePlan, shareCarePlan } from '@/lib/system-care/sharedPlan';
import { consequence, needsTypedDelete, busyTools } from '@/lib/system-care/cleanup/impact';
import CheckReview from './CheckReview.vue';
import CarePreferences from './CarePreferences.vue';
const props = defineProps<{ context: SystemCareContext; enabled: boolean }>();
const emit = defineEmits<{ request: [event: SystemCareRequest]; active: [show: boolean]; recovery: []; guide: []; quick: [] }>();
const provided = useCarePlan();
const run =
  provided?.run ??
  useCareRun(
    () => props.context,
    (e) => emit('request', e),
  );
const localPlan = provided ?? shareCarePlan(run, () => (run.stage.value = 'review'));
const { groups, detailed } = localPlan;
const {
  aged,
  stage,
  stopMoves,
  progress,
  checked,
  data,
  keys,
  confirmed,
  cards,
  summary,
  rows,
  selection,
  needsClosed,
  idle,
  amount,
  finished,
  parts,
  pending,
  held,
  message,
  leave,
  review,
  start,
  apply,
  finish,
} = run;
const title = ref<HTMLElement>();
const mode = ref<PlanKind>('cleanup');
const prefs = ref<'history' | 'ignore'>();
const word = ref('');
const discard = ref<number>();
const trashIndex = ref<number>();
const batch = computed(() => (discard.value === undefined ? undefined : parts.value[discard.value]));
const batchNeedsDelete = computed(() => !batch.value || needsTypedDelete(batch.value.moved));
const trashBatch = computed(() => (trashIndex.value === undefined ? undefined : parts.value[trashIndex.value]));
const binName = computed(() => (props.context.snapshot?.platform === 'windows' ? 'Recycle Bin' : 'Trash'));
const changing = computed(() => props.context.busy || !props.context.visible || !!savingSettings.value || pending.value);
const result = computed(() => parts.value.flatMap((p) => p.moved));

const when = computed(() => new Date(checked.value).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' }));
const working = computed(() => stage.value === 'checking');
watch(stage, async (next) => {
  emit('active', next !== 'welcome');
  await nextTick();
  if (!props.context.visible || next === 'checking' || next === 'moving') return;
  title.value?.focus({ preventScroll: true });
  const panel = title.value?.closest('[role=tabpanel]');
  if (panel) panel.scrollTop = 0;
});
watch(
  () => props.context.visible,
  (shown) => {
    if (!shown) {
      prefs.value = undefined;
      close();
    }
  },
);
function gap(id: Card['id']) {
  const d = data.value;
  switch (id) {
    case 'apps':
      return 'Some app or startup locations were skipped.';
    case 'storage':
      return 'Free space on the temporary drive is unknown.';
    case 'maintenance':
      return 'A workspace or warning reading is missing.';
    case 'performance':
      return d.performance?.totalCpuPercent != null ? 'Some app readings were unavailable.' : 'CPU readings were unavailable.';
    case 'cleanup':
      if (held.value === null) return 'Recovery could not be fully read.';
  }
  const plan = d[id];
  if (!plan) return 'No cache reading is available.';
  if (plan.limited) return 'Only part of these folders was checked.';
  const first = plan.sources.find((s) => !['Missing', 'Checked'].includes(s.status));
  return first ? first.name + ' · ' + first.status : 'Recent list setting unavailable.';
}
const toReview = computed(() => behindCount(data.value.apps));
function open(card: Card) {
  if (working.value) return;
  if (card.id === 'cleanup' || card.id === 'privacy') {
    mode.value = card.id;
    stage.value = 'review';
    return;
  }
  if (card.id === 'storage') {
    emit('request', { type: 'navigate', section: 'storage', task: hiddenHeadline(props.context.drive) ? 'hidden' : undefined });
    return;
  }
  if (card.id === 'apps' && !run.newLogins.value && toReview.value)
    return emit('request', { type: 'navigate', section: 'apps', task: 'behind' });
  if (card.id === 'apps') emit('request', { type: 'inventory', kind: 'startup' });
  else
    emit('request', {
      type: 'navigate',
      section: card.id,
      task: card.id === 'performance' ? 'processes' : card.id === 'maintenance' ? 'ready' : 'large',
    });
}
function close() {
  word.value = '';
  discard.value = undefined;
  trashIndex.value = undefined;
}
function remove() {
  if (discard.value === undefined) return;
  const token = batchNeedsDelete.value ? word.value : 'CONFIRM';
  if (batchNeedsDelete.value && token !== 'DELETE') return;
  void finish(discard.value, 'discard', token);
  close();
}
function moveToTrash() {
  if (trashIndex.value === undefined) return;
  void finish(trashIndex.value, 'trash', '');
  close();
}
async function openTrash() {
  try {
    await call('careOpenTrash');
  } catch {
    message.value = 'Could not open ' + binName.value + '. Open it in your file manager.';
  }
}
async function ignore(source: string) {
  const key = keyFor(source);
  if (savingSettings.value || settings.careIgnored.includes(key)) return;
  await saveSettings({ careIgnored: [...settings.careIgnored, key] });
  if (!settings.careIgnored.includes(key)) message.value = 'Could not save this exception.';
}
function openRecovery() {
  emit('recovery');
}
const welcome = computed(() => hero('overview', data.value, 0, held.value, null));
const available = computed(() =>
  groups.value
    .filter((g) => g.kind === 'cleanup' || g.kind === 'privacy' || g.kind === 'folders')
    .reduce((n, g) => n + g.bytes, 0),
);
const current = computed(() => cards.value.find((c) => !finished.value.includes(c.id)) ?? cards.value[0]!);
const fact = computed(() => {
  const n = appCount(data.value, 'app');
  if (n !== null) return appLabel(data.value);
  const free = props.context.drive?.free ?? data.value.storage?.scratchFree;
  return free == null ? finished.value.length + ' of 6 checks finished' : bytes(free) + ' free';
});
const homeLevel = computed(() => spaceLevel(props.context.drive?.free, props.context.drive?.capacity));
const lowHome = computed(() => ['urgent', 'low', 'full'].includes(homeLevel.value));
const cachePartial = computed(() => cards.value.some((c) => (c.id === 'cleanup' || c.id === 'privacy') && c.partial));
const waiting = computed(() => waitingCaches(data.value.cleanup, data.value.privacy, data.value.folders));
const answering = ref(false);
const warningError = ref(false);
const offer = computed(() => {
  const prior = background.value ?? data.value.maintenance;
  return settings.careWarningChoice == null && prior && !prior.error && !prior.running && !prior.settings.enabled;
});
async function chooseWarning(yes: boolean) {
  if (!offer.value || savingSettings.value || answering.value) return;
  answering.value = true;
  warningError.value = false;
  try {
    if (yes) {
      const current = await call('careMonitor');
      if (current.error) throw new Error();
      const next = current.settings.enabled
        ? current
        : await call('careSetMonitor', {
            settings: {
              ...current.settings,
              enabled: true,
              intervalMinutes: 5,
              minimumGiB: warningLimit(data.value.storage),
              cpuPercent: 0,
            },
          });
      acceptMonitor(next);
      if (!next.settings.enabled || next.error) throw new Error();
    }
    await saveSettings({ careWarningChoice: yes });
    if (settings.careWarningChoice !== yes) warningError.value = true;
  } catch {
    warningError.value = true;
  } finally {
    answering.value = false;
  }
}
const primary = computed(() =>
  lowHome.value || cards.value.some((c) => c.id === 'storage' && c.state === 'attention')
    ? 'Low on space'
    : available.value >= 1_000_000
      ? (cachePartial.value ? 'At least ' : '') + bytes(available.value) + ' to review'
      : run.newLogins.value
        ? 'New login items'
        : summary.value.title,
);
const tiles = computed(() => cards.value.filter((c) => c.id !== 'maintenance'));
const pickedGroups = computed(() => groups.value.filter((g) => g.picked));
const page = ref(0);
watch(stage, () => (page.value = 0));
const detailsOpen = ref(new Set<number>());
function toggleDetails(i: number) {
  if (detailsOpen.value.has(i)) detailsOpen.value.delete(i);
  else detailsOpen.value.add(i);
}
function tile(card: Card) {
  switch (card.id) {
    case 'cleanup':
      return available.value
        ? available.value < 1_000_000
          ? 'Under 1 MB'
          : bytes(available.value)
        : cachePartial.value
          ? 'Incomplete'
          : 'No matches';
    case 'apps': {
      if (run.newLogins.value) return run.newLogins.value + ' new';
      return appLabel(data.value);
    }
    case 'privacy':
      return browserCheck(data.value.privacy);
    case 'performance':
      return speed(data.value);
    case 'storage':
      return props.context.drive?.free != null ? bytes(props.context.drive.free) + ' free' : card.value;
    default:
      return card.value;
  }
}
function note(card: Card) {
  if (card.id === 'cleanup')
    return available.value
      ? cachePartial.value
        ? 'Found so far. Some places were skipped.'
        : 'Check before moving to Safety Net.'
      : waiting.value.length
        ? 'Some caches are locked or too recent.'
        : 'Only eligible cache files count here.';
  if (card.id === 'privacy') return 'Page caches and QuireHut’s recent list.';
  if (card.id === 'storage' && props.context.drive?.free != null) {
    if (lowHome.value) return homeLevel.value === 'low' ? 'Low space on your home drive.' : 'Under 5 GB left on your home drive.';
    const hidden = hiddenHeadline(props.context.drive);
    if (hidden) return bytes(hidden) + ' in hidden places';
    return card.state === 'attention' ? card.detail : 'On your home drive.';
  }
  if (card.id === 'apps' && run.newLogins.value) return 'Added to your login items.';
  if (card.id === 'apps' && toReview.value) return toReview.value + ' to review behind the scenes.';
  if (card.id === 'apps') return card.partial ? 'Some locations weren’t checked.' : card.value;
  if (card.id === 'performance') return card.detail.replace(/\b[\w.-]*virtualization[\w.-]*/i, 'A virtual machine');
  return card.detail;
}
function explain(kind: string, name: string) {
  if (kind === 'project') return 'Close the editor and stop builds first. Your next build may take longer.';
  if (kind === 'copies') return 'Only extra copies move. The copy you chose stays.';
  if (name.endsWith(' · compiled scripts')) return 'The editor rebuilds this code as you use it.';
  const plans = [data.value.cleanup, data.value.privacy, data.value.folders];
  const known = plans.flatMap((plan) => plan?.sources ?? []).find((source) => source.name === name)?.returns;
  return known ?? consequence(name, kind === 'privacy', kind === 'leftovers');
}
const icons: Record<PlanKind, string> = {
  privacy: 'privacy',
  copies: 'document',
  leftovers: 'apps',
  cleanup: 'package',
  project: 'code',
  folders: 'package',
};
const labels: Record<PlanKind, string> = {
  project: 'Project builds',
  folders: 'Build folders and installers',
  cleanup: 'App caches',
  privacy: 'Browser caches',
  copies: 'Exact copies',
  leftovers: 'Left behind',
};
const pendingAll = ref(false);
async function undoAll() {
  pendingAll.value = true;
  try {
    await run.restoreAll();
  } finally {
    pendingAll.value = false;
  }
}
</script>

<template>
  <RoomScene v-if="stage === 'welcome'" room="overview" :info="welcome" :disabled="!enabled" @open="start()" />
  <div v-else-if="working" class="checking">
    <div class="ring">
      <svg viewBox="0 0 100 100" aria-hidden="true">
        <circle cx="50" cy="50" r="48" stroke="#fff3" fill="none" stroke-width="2.6" />
        <circle
          cx="50"
          cy="50"
          r="48"
          fill="none"
          stroke="var(--mint)"
          stroke-width="2.6"
          stroke-linecap="round"
          pathLength="6"
          :stroke-dasharray="finished.length + ' 6'"
        />
      </svg>
      <CareIcon :key="current.id" :name="rooms[current.id][1]" />
    </div>
    <h2 role="status">{{ steps[current.id] }}</h2>
    <p>{{ fact }}</p>
    <ol>
      <li v-for="card in cards" :key="card.id" :class="{ now: card.id === current.id, done: finished.includes(card.id) }">
        <CareIcon :name="rooms[card.id][1]" /><span class="sr">{{ rooms[card.id][0] }}</span
        >{{ finished.includes(card.id) ? 'Done' : card.id === current.id ? 'Now' : 'Next' }}
      </li>
    </ol>
    <button type="button" class="btn" data-testid="sc-stop-check" @click="leave('stopped')">Stop</button>
  </div>
  <div v-else-if="stage === 'results'" class="report" data-testid="sc-results">
    <div class="care-actions">
      <div class="grow">
        <h2 tabindex="-1" ref="title">{{ primary }}</h2>
        <details v-if="summary.partial" class="partial">
          <summary>{{ summary.importantGap ? 'Not fully checked' : 'Detailed' }} · {{ when }}</summary>
          <p v-for="card in cards.filter((c) => c.partial)" :key="card.id">{{ rooms[card.id][0] }} · {{ gap(card.id) }}</p>
        </details>
        <p v-else>Checked {{ when }} · Your own files stay.</p>
      </div>
      <button class="scene-cta" data-testid="sc-review-groups" @click="stage = 'review'">
        {{ amount ? 'Review ' + bytes(amount) : available ? 'Review files' : 'See details' }}
      </button>
    </div>
    <div class="tiles">
      <article
        v-for="(card, i) in tiles"
        :key="card.id"
        :class="['result', card.id]"
        :style="{ ...scene(card.id), '--order': i }"
      >
        <button :data-testid="'sc-check-' + card.id" @click="open(card)">
          <span>{{ rooms[card.id][0] }}</span>
          <strong>{{ tile(card) }}</strong>
          <span class="tile-note">{{ note(card) }}</span>
          <CareIcon :name="rooms[card.id][1]" />
        </button>
      </article>
    </div>
    <div class="links">
      <div v-if="offer" class="warning-choice" data-testid="sc-warning-choice">
        <span :title="'Every 5 minutes while open · below ' + warningLimit(data.storage) + ' GiB'"
          >Warn when space runs low?</span
        >
        <button class="btn" :disabled="answering || !!savingSettings" @click="chooseWarning(true)">Yes</button>
        <button class="btn" :disabled="answering || !!savingSettings" @click="chooseWarning(false)">No</button>
      </div>
      <span v-if="warningError" role="status">Check warnings in Fix it.</span>
      <button @click="emit('request', { type: 'navigate', section: 'maintenance' })">Fix it</button>
      <button @click="prefs = 'history'" data-testid="sc-check-history">History</button>
      <button @click="prefs = 'ignore'" data-testid="sc-check-ignored">Ignore list</button>
      <button @click="start()" :disabled="!!selection.length" title="Clear selected files before checking again">
        Check again
      </button>
      <button @click="leave()">Done</button>
    </div>
  </div>
  <p class="care-note" v-if="aged && ['results', 'review', 'confirm'].includes(stage)">
    This reading is out of date. Selected files are checked again before moving.
  </p>
  <div v-if="stage === 'review'" class="care-panel">
    <div class="care-actions">
      <button type="button" class="btn" @click="stage = 'results'">‹ Results</button>
      <h2 class="grow" tabindex="-1" ref="title">Review files</h2>
      <button class="btn" @click="detailed = !detailed">{{ detailed ? 'Show groups' : 'Individual files' }}</button>
      <button
        type="button"
        class="btn"
        @click="
          mode = mode === 'privacy' ? 'cleanup' : 'privacy';
          detailed = true;
        "
      >
        {{ mode === 'privacy' ? 'Other caches' : 'Browser caches' }}
      </button>
    </div>
    <CacheCoverage :drive="context.drive" :plans="[data.cleanup, data.privacy, data.folders]" />
    <p v-for="n in openNotes(rows.map((r) => r.item))" :key="n.program" class="care-note" data-testid="sc-open-program">
      {{ n.words }} {{ n.builds ? 'Its caches and build folders are not selected.' : 'Its caches are not selected.' }}
    </p>
    <template v-if="!detailed">
      <div v-if="!groups.length" class="care-note">No eligible files in the locations checked.</div>
      <div v-for="g in groups" :key="g.key" class="group" :class="{ marked: g.picked }">
        <label>
          <input
            type="checkbox"
            data-testid="sc-check-item"
            :aria-label="'Select ' + g.name"
            :checked="g.selected"
            :indeterminate="!!g.picked && !g.selected"
            @change="(provided ?? localPlan).toggle(g.key)"
          />
          <CareIcon :name="icons[g.kind]" />
          <span class="grow"
            ><strong>{{ g.name }}</strong
            ><span class="hint">{{ explain(g.kind, g.name) }}</span></span
          >
          <strong>{{ bytes(g.bytes) }}</strong>
        </label>
        <details>
          <summary>Why is this here?</summary>
          {{ labels[g.kind] }} · {{ plural(g.count, 'file') }} · {{ g.safety }}. Check the individual files before choosing.
        </details>
        <button
          v-if="g.kind !== 'leftovers'"
          class="btn quiet"
          data-testid="sc-always-leave"
          :disabled="!!savingSettings"
          @click="ignore(g.name)"
        >
          Always leave this
        </button>
      </div>
      <details v-if="summary.partial">
        <summary>What could not be checked?</summary>
        <p v-for="card in cards.filter((c) => c.partial)" :key="card.id">{{ card.title }} · {{ gap(card.id) }}</p>
      </details>
    </template>
    <template v-else>
      <div class="care-actions">
        <button
          v-for="kind in ['cleanup', 'privacy', 'copies', 'leftovers', 'project', 'folders'] as const"
          v-show="data[kind]"
          :key="kind"
          class="btn"
          :aria-pressed="mode === kind"
          @click="mode = kind"
        >
          {{ labels[kind] }}
        </button>
      </div>
      <CheckReview :key="mode" :mode="mode" :rows="rows" :plan="data[mode] ?? null" v-model="keys" @ignore="ignore" />
    </template>
    <div class="bar care-actions">
      <div class="grow">
        <h3 v-if="selection.length">{{ selection.length }} selected · {{ bytes(amount) }}</h3>
        <span>Moving to Safety Net won’t free space yet.</span>
      </div>
      <button class="btn quiet" :disabled="!selection.length" @click="keys = []">Clear</button>
      <button class="btn primary" :disabled="!selection.length || changing" data-testid="sc-review-plan" @click="review">
        Review plan
      </button>
    </div>
  </div>
  <div v-if="stage === 'confirm' || stage === 'moving'" class="care-card">
    <h2 ref="title" tabindex="-1">{{ stage === 'moving' ? 'Moving to Recovery…' : 'Review plan' }}</h2>
    <h3>{{ plural(selection.length, 'item') }} · {{ bytes(amount) }}</h3>
    <p>These files will stay on this drive. You can restore them from Recovery. Other files and sign-ins stay in place.</p>
    <ul class="care-list scroll chosen" aria-label="Files in this plan" tabindex="0">
      <li
        v-for="row in selection.slice(page * 80, page * 80 + 80)"
        :key="row.item.id"
        :class="{ completed: progress.get(row.item.id) === 'moved' }"
      >
        <CareIcon :name="icons[row.kind]" />
        <span class="grow"
          ><bdi>{{ row.item.source }} · {{ row.item.name }}</bdi>
          <span v-if="row.item.keeper" class="hint" data-testid="sc-confirm-keeper"
            >Keep <bdi>{{ row.item.keeper }}</bdi></span
          ></span
        >
        {{ stage === 'moving' ? (progress.get(row.item.id) ?? 'Waiting') : exact(row.item.bytes) }}
      </li>
    </ul>
    <div v-if="selection.length > 80" class="care-actions">
      <button class="btn" :disabled="!page" @click="page--">Previous</button> Page {{ page + 1 }} of
      {{ Math.ceil(selection.length / 80) }}
      <button class="btn" :disabled="(page + 1) * 80 >= selection.length" @click="page++">Next</button>
    </div>
    <p v-for="g in pickedGroups" :key="g.key">{{ g.name }} · {{ g.picked }} selected · {{ explain(g.kind, g.name) }}</p>
    <p class="hint">Apps may need to download these again. Nothing is permanently deleted.</p>
    <template v-if="stage === 'confirm'">
      <label v-if="needsClosed" class="row"
        ><input type="checkbox" v-model="confirmed" data-testid="sc-check-closed" />I’ve closed the
        {{ openPrograms(selection.map((r) => r.item)).length ? 'other apps' : 'apps' }} and browsers using these files.</label
      >
      <div class="care-actions">
        <button type="button" class="btn" @click="stage = 'results'">Back to results</button>
        <button
          type="button"
          class="btn primary"
          :disabled="changing || (needsClosed && !confirmed)"
          data-testid="sc-check-apply"
          @click="apply"
        >
          Clean {{ bytes(amount) }}
        </button>
      </div>
    </template>
    <template v-else>
      <progress :value="progress.size" :max="selection.length" aria-label="Completed items" />
      <button type="button" class="btn" data-testid="sc-moving-stop" @click="stopMoves">Stop</button>
    </template>
  </div>
  <div v-if="stage === 'stopped' || stage === 'expired'" class="care-card state" role="status">
    <AppIcon name="history" :size="36" />
    <h2 ref="title" tabindex="-1">{{ stage === 'expired' ? 'Check again before making changes' : 'Check cancelled' }}</h2>
    <p>{{ stage === 'expired' ? 'The review is out of date.' : 'No files changed.' }}</p>
    <div class="care-actions">
      <button class="btn primary" type="button" @click="start()">Check again</button
      ><button type="button" class="btn" @click="leave()">Done</button>
    </div>
  </div>
  <template v-if="stage === 'finished'">
    <div class="care-card receipt">
      <CareIcon name="overview" class="settle" />
      <div class="grow">
        <h2 tabindex="-1" ref="title" data-testid="sc-check-finished">
          {{ result.length ? 'Ready to free ' + bytes(total(result)) : 'Check complete' }}
        </h2>
        <p>
          {{
            result.length
              ? 'Held in Recovery until you choose Free space now or Move to ' +
                binName +
                '. Moving freed 0 B yet — undo anytime before freeing.'
              : 'Review each result below.'
          }}
        </p>
      </div>
      <button class="btn" type="button" :disabled="changing" @click="openRecovery">Open Recovery</button>
      <button class="btn" type="button" :disabled="changing" @click="leave()">Done</button>
    </div>
    <button
      v-if="parts.filter((p) => p.moved.length).length > 1"
      :disabled="changing || pendingAll"
      @click="undoAll"
      class="btn primary"
    >
      Undo all moves
    </button>
    <article v-for="(part, i) in parts" :key="part.kind" class="care-card" data-testid="sc-check-outcome">
      <h3>{{ labels[part.kind] }}</h3>
      <p role="status">
        {{ part.moved.length }} held · {{ part.restored.length }} restored ·
        <template v-if="part.trashed.length">{{ part.trashed.length }} in {{ binName }} · </template>
        {{ part.discarded.length }} deleted · {{ part.skipped.length }} skipped · {{ part.failed.length }} unverified
      </p>
      <div v-if="part.trashed.length" class="care-actions">
        <p class="care-note grow">Space comes back only when you empty {{ binName }}. QuireHut never empties it.</p>
        <button type="button" class="btn" data-testid="sc-open-trash" :disabled="changing" @click="openTrash">
          <AppIcon name="trash" :size="16" />Open {{ binName }}
        </button>
      </div>
      <p v-if="part.failed.length || part.skipped.length" class="care-note">
        {{ busyTools(part.items, part.report?.outcomes ?? []) }}
        {{
          part.report?.outcomes.some((o) => o.status === 'untrashed')
            ? binName + ' did not take every item. Those stay in Recovery. Check that it is on for this drive, or restore them.'
            : 'A file may have changed, moved or been in use. Check Recovery before trying again.'
        }}
      </p>
      <p v-if="part.discarded.length && part.report?.availableChange != null" class="care-value">
        {{
          part.report.availableChange === 0
            ? 'Free space unchanged'
            : bytes(Math.abs(part.report.availableChange)) + (part.report.availableChange > 0 ? ' more free' : ' less free')
        }}
      </p>
      <p v-if="part.discarded.length" class="care-note">
        {{
          part.report?.availableBefore != null && part.report.availableAfter != null
            ? 'Free space changed from ' +
              bytes(part.report.availableBefore) +
              ' to ' +
              bytes(part.report.availableAfter) +
              '. Other work may affect this reading.'
            : 'Change in free space unavailable.'
        }}
      </p>
      <details @toggle="toggleDetails(i)">
        <summary>See details</summary>
        <ul v-if="detailsOpen.has(i)" class="care-list">
          <li v-for="item in part.items" :key="item.id">
            <span class="grow">{{ item.source }} · {{ item.name }}</span
            >{{ bytes(item.bytes) }} ·
            {{
              part.moved.includes(item)
                ? 'Moved'
                : part.restored.includes(item)
                  ? 'Restored'
                  : part.discarded.includes(item)
                    ? 'Deleted'
                    : part.trashed.includes(item)
                      ? 'In ' + binName
                      : part.skipped.includes(item)
                        ? 'Skipped'
                        : 'Unverified'
            }}
          </li>
        </ul>
      </details>
      <div v-if="part.moved.length" class="care-actions">
        <button
          type="button"
          class="btn primary"
          :disabled="changing"
          data-testid="sc-check-undo"
          @click="finish(i, 'restore', '')"
        >
          <AppIcon name="undo" :size="17" />Undo move
        </button>
        <button
          type="button"
          class="btn"
          :disabled="changing || part.moved.some((item) => protectedSource(item.source, settings.careIgnored))"
          v-if="part.kind === 'cleanup' || part.kind === 'privacy'"
          data-testid="sc-check-delete"
          @click="discard = i"
        >
          Free space now · {{ bytes(total(part.moved)) }}
        </button>
        <button
          type="button"
          class="btn"
          :disabled="changing || part.moved.some((item) => protectedSource(item.source, settings.careIgnored))"
          v-if="part.kind !== 'cleanup' && part.kind !== 'privacy'"
          data-testid="sc-check-trash"
          @click="trashIndex = i"
        >
          <AppIcon name="trash" :size="16" />Move to {{ binName }} · {{ bytes(total(part.moved)) }}
        </button>
      </div>
    </article>
  </template>
  <IdleQuestion v-if="idle.question.value" :question="idle.question.value" @answer="idle.answer" />
  <p v-if="message" role="alert" class="care-note">{{ message }}</p>
  <ModalDialog v-if="batch" title="Free space now?" @close="close">
    <p>
      {{ plural(batch.moved.length, 'item') }} · {{ exact(total(batch.moved)) }}. You cannot undo this.
      {{
        batchNeedsDelete
          ? 'Apps may need to download these again, and an older version may no longer be available.'
          : 'These files rebuild themselves when the app or browser runs again.'
      }}
    </p>
    <ul class="care-list scroll chosen" tabindex="0">
      <li v-for="item in batch.moved" :key="item.id">{{ item.source }} · {{ item.name }} · {{ bytes(item.bytes) }}</li>
    </ul>
    <label v-if="batchNeedsDelete"
      >Type DELETE to confirm <input v-model="word" class="input" autocomplete="off" data-testid="sc-check-delete-word"
    /></label>
    <div class="care-actions">
      <button type="button" class="btn" @click="close">Cancel</button
      ><button
        type="button"
        class="btn danger"
        data-testid="sc-check-delete-confirm"
        :disabled="(batchNeedsDelete && word !== 'DELETE') || changing"
        @click="remove"
      >
        Free space now
      </button>
    </div>
  </ModalDialog>
  <ModalDialog v-if="trashBatch" :title="'Move to ' + binName + '?'" @close="close">
    <p>
      {{ plural(trashBatch.moved.length, 'item') }} · {{ exact(total(trashBatch.moved)) }}.
      {{
        trashBatch.kind === 'copies'
          ? 'Your verified kept original stays in place. You can still restore moved copies from ' + binName + '.'
          : 'You can restore these files from ' + binName + '.'
      }}
      Space comes back only when you empty {{ binName }}. QuireHut never empties it.
    </p>
    <ul class="care-list scroll chosen" tabindex="0">
      <li v-for="item in trashBatch.moved" :key="item.id">{{ item.source }} · {{ item.name }} · {{ bytes(item.bytes) }}</li>
    </ul>
    <div class="care-actions">
      <button type="button" class="btn" @click="close">Cancel</button
      ><button type="button" class="btn primary" data-testid="sc-trash-confirm" :disabled="changing" @click="moveToTrash">
        Move to {{ binName }}
      </button>
    </div>
  </ModalDialog>
  <CarePreferences v-if="prefs" :page="prefs" @close="prefs = undefined" />
</template>
<style scoped>
.checking {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  min-height: 100%;
  gap: 1.55cqh;
  text-align: center;
}
.ring {
  position: relative;
  width: min(38cqw, 44cqh, 490px);
  aspect-ratio: 1;
  display: grid;
  place-items: center;
}
.ring svg {
  position: absolute;
  inset: 0;
  transform: rotate(-90deg);
}
.ring circle {
  transition: stroke-dasharray 0.22s;
}
.ring img {
  width: 80%;
  animation: care-rise 0.24s both;
}
h2 {
  font: 650 clamp(29px, min(3.55cqw, 5.4cqh), 56px)/1.07 var(--display);
  letter-spacing: -0.045em;
}
.checking ol {
  display: flex;
  gap: 1cqw;
  margin: 1cqh 0;
}
.checking li {
  display: grid;
  place-items: center;
  gap: 4px;
  width: min(8.5cqw, 11cqh);
  min-width: 56px;
  padding: 1.2cqh 0;
  background: #ffffff1a;
  border-radius: 20px;
  border: 1px solid var(--line);
  font-size: 13px;
  font-weight: 550;
}
.checking li img {
  width: 60%;
  opacity: 0.48;
}
.checking li:is(.now, .done) img {
  opacity: 1;
}
.checking li.now {
  border-color: var(--mint);
  background: #ffffff33;
}
.report {
  display: grid;
  grid-template-rows: auto minmax(325px, 1fr) auto;
  gap: 1.5cqh;
  height: 100%;
}
.report summary,
.report p {
  margin-top: 5px;
  font-size: clamp(13px, 1.3cqw, 17px);
}
.partial[open] {
  max-height: 22cqh;
  overflow: auto;
}
.tiles {
  display: grid;
  grid-template-columns: 1.18fr 1fr 1fr;
  grid-template-rows: repeat(2, minmax(0, 1fr));
  gap: clamp(9px, 1.4cqw, 22px);
}
.result {
  position: relative;
  overflow: hidden;
  border-radius: clamp(19px, 2.4cqw, 32px);
  border: 1px solid var(--line);
  background:
    radial-gradient(ellipse at 70% 58%, var(--light), transparent 72%), linear-gradient(135deg, var(--edge), var(--base));
  animation: care-rise 0.28s var(--ease) both;
  animation-delay: calc(44ms * var(--order));
}
.result:focus-within,
.result:hover {
  border-color: var(--mint);
  box-shadow: 0 0 0 2px var(--mint);
}
.result button {
  display: flex;
  flex-direction: column;
  text-align: left;
  width: 100%;
  height: 100%;
  color: white;
  padding: clamp(13px, min(2cqw, 2.7cqh), 32px);
  font-size: clamp(14px, 1.4cqw, 18px);
  font-weight: 550;
}
.result strong {
  font: 660 clamp(25px, min(2.85cqw, 4.2cqh), 48px)/1.06 var(--display);
  letter-spacing: -0.04em;
  margin: 5px 0;
}
.result .tile-note {
  font-size: clamp(13px, 1.12cqw, 17px);
  font-weight: 400;
  line-height: 1.32;
  width: 78%;
}
.result img {
  position: absolute;
  width: min(57%, 24cqh, 280px);
  right: -5%;
  bottom: -10%;
  z-index: -1;
  transition: transform 0.24s;
}
.result button:hover img {
  transform: translate(-3%, -4%) rotate(-3deg);
}
.cleanup {
  grid-row: span 2;
}
.cleanup strong {
  font-size: clamp(32px, min(4.3cqw, 6cqh), 70px);
}
.cleanup img {
  width: min(108%, 51cqh, 520px);
  right: -4%;
  bottom: -6%;
}
.warning-choice {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 14px;
  margin-right: auto;
}
.warning-choice button {
  border: 1px solid var(--line);
}
.links {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
  justify-content: flex-end;
}
.links button {
  padding: 5px 11px;
  font-size: 14px;
  color: inherit;
  border-radius: 12px;
}
.links button:hover {
  background: #ffffff20;
}
.links > button:first-child {
  margin-right: auto;
}
.bar {
  position: sticky;
  bottom: 0;
  padding: 14px;
  border: 1px solid var(--line);
  background: var(--edge);
  border-radius: 20px;
}
.group {
  display: grid;
  grid-template-columns: minmax(210px, 1fr) minmax(150px, 26%) auto;
  align-items: center;
  gap: 2cqw;
  background: var(--panel);
  border: 1px solid var(--line);
  padding: 16px;
  border-radius: 22px;
}
.group.marked {
  border-color: var(--mint);
  box-shadow: inset 0 0 0 1px var(--mint);
}
.group label {
  display: flex;
  align-items: center;
  gap: 14px;
  cursor: pointer;
}
.group label img {
  width: clamp(40px, 4cqw, 58px);
}
.group label strong {
  font-size: 17px;
}
.group label span {
  display: block;
}
.group summary {
  cursor: pointer;
}
.group input {
  width: 20px;
  height: 20px;
  flex: none;
}
.receipt {
  display: flex !important;
  align-items: center;
  gap: 20px;
  flex-wrap: wrap;
}
.settle {
  width: min(24cqw, 240px);
  animation: care-rise 0.46s both;
}
.chosen {
  max-height: 36cqh;
}
.chosen img {
  width: 40px;
}
.chosen .grow {
  overflow-wrap: anywhere;
}
.chosen .hint {
  display: block;
}
.state {
  text-align: center;
  justify-items: center;
  align-content: center;
  min-height: 80%;
}
@container care (max-height:700px) {
  .result:not(.cleanup) img {
    width: min(43%, 17cqh);
  }
  .result button {
    padding: 13px;
  }
  .result .tile-note {
    max-width: 70%;
  }
  .report {
    gap: 7px;
  }
  .checking li {
    border-radius: 15px;
  }
  .cleanup img {
    width: min(95%, 43cqh);
  }
}
@container care (max-width:780px) {
  .group {
    grid-template-columns: 1fr auto;
  }
  .group label {
    grid-column: span 2;
  }
  .result strong {
    font-size: 21px;
  }
  .result .tile-note {
    width: 100%;
    font-size: 13px;
  }
  .result:not(.cleanup) img {
    width: 32%;
  }
}
</style>
