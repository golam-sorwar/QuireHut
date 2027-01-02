<script setup lang="ts">
import { behindCount } from '@/lib/system-care/apps/behind';
import { hiddenHeadline } from '@/lib/system-care/storage/hidden';
import { computed, ref, shallowRef, watch, watchEffect, nextTick } from 'vue';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import { useCareRun } from '@/lib/system-care/careRun';
import { keyFor, protectedSource, total, type Card, type PlanKind } from '@/lib/system-care/check';
import { saveSettings, savingSettings, settings } from '@/lib/store';
import type { CareItem } from '@/bindings/CareItem';
import { bytes, exact, plural } from '@/lib/format';
import { leftGroups, spaceWords } from '@/lib/system-care/receipt';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import RoomScene from './RoomScene.vue';
import CareIcon from './CareIcon.vue';
import { call } from '@/lib/bridge';
import { acceptMonitor, background } from '@/lib/system-care/maintenance/background';
import { browserCheck, coverageGaps, incomplete, waitingCaches, spaceLevel, warningLimit } from '@/lib/system-care/coverage';
import IdleQuestion from './cleanup/IdleQuestion.vue';
import QuitApp from './performance/QuitApp.vue';
import { openNotes } from '@/lib/system-care/cleanup/idle';
import CacheCoverage from './cleanup/CacheCoverage.vue';
import { rooms, scene, steps, speed, hero, appCount, appLabel } from '@/lib/system-care/scenes';
import { useCarePlan, shareCarePlan } from '@/lib/system-care/sharedPlan';
import { beforeMoving, everyName, needsTypedDelete } from '@/lib/system-care/cleanup/impact';
import CheckReview from './CheckReview.vue';
import PlanGroup from './PlanGroup.vue';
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
const { detailed } = localPlan;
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
  reviewed: rows,
  reviewScope,
  retrying,
  releasable,
  selection,
  toClose,
  needsClosed,
  space,
  unsuggested,
  waiting: onHold,
  inLine,
  idle,
  amount,
  finished,
  parts,
  pending,
  held,
  message,
  leave,
  start,
  apply,
  finish,
  lookAgain,
} = run;
const groups = computed(() => {
  if (!reviewScope.value) return localPlan.groups.value;
  const ids = new Set(reviewScope.value);
  return localPlan.groups.value.filter((g) => g.ids.every((id) => ids.has(id)));
});
function clearShown() {
  const shown = new Set(rows.value.map((r) => r.item.id));
  keys.value = keys.value.filter((id) => !shown.has(id));
}
// Held files can change in Recovery, which is another room of this page, or in another tab.
watch(
  () => props.context.visible,
  (shown) => {
    if (shown) void lookAgain();
  },
);
const title = ref<HTMLElement>();
const mode = ref<PlanKind>('cleanup');
const prefs = ref<'history' | 'ignore'>();
const word = ref('');
const choice = ref<{ action: 'discard' | 'trash'; index: number; batch: string; items: CareItem[] }>();
const discard = computed(() => (choice.value?.action === 'discard' ? choice.value : undefined));
const trash = computed(() => (choice.value?.action === 'trash' ? choice.value : undefined));
const batchNeedsDelete = computed(() => !discard.value || needsTypedDelete(discard.value.items));
const binName = computed(() => (props.context.snapshot?.platform === 'windows' ? 'Recycle Bin' : 'Trash'));
const changing = computed(() => props.context.busy || !props.context.visible || !!savingSettings.value || pending.value);
const itemsOf = (key: 'moved' | 'restored' | 'discarded' | 'trashed' | 'gone' | 'skipped' | 'failed') =>
  parts.value.flatMap((p) => p[key]);
/** What happened to the files, in files and sizes. Free space is a reading of its own. */
const tally = computed(() =>
  (
    [
      ['Held in Recovery', itemsOf('moved')],
      ['Put back', itemsOf('restored')],
      ['In ' + binName.value, itemsOf('trashed')],
      ['Deleted', itemsOf('discarded')],
      ['No longer in Recovery', itemsOf('gone')],
      ['Skipped', itemsOf('skipped')],
      ['Not verified', itemsOf('failed')],
    ] as const
  )
    .filter(([, items]) => items.length)
    .map(([name, items]) => ({ name, count: items.length, size: bytes(total(items)) })),
);
const headline = computed(() => {
  const later = !!space.value && space.value.action !== 'move';
  const changed = later || (['restored', 'trashed', 'discarded', 'gone'] as const).some((key) => itemsOf(key).length);
  for (const [key, words] of [
    ['moved', changed ? ' held in Recovery' : ' moved to Recovery'],
    ['trashed', ' moved to ' + binName.value],
    ['discarded', ' deleted'],
    ['restored', ' put back'],
    ['gone', ' no longer in Recovery'],
  ] as const) {
    const items = itemsOf(key);
    if (items.length) return bytes(total(items)) + words;
  }
  // The move itself went well, so a refused undo must not read as if nothing had moved.
  if (later) return 'Open Recovery to see what is held';
  return itemsOf('failed').length ? 'The move could not be verified' : 'Nothing was moved';
});
function counts(part: (typeof parts.value)[number]) {
  const rows: [number, string][] = [
    [part.moved.length, 'held'],
    [part.restored.length, 'restored'],
    [part.trashed.length, 'in ' + binName.value],
    [part.discarded.length, 'deleted'],
    [part.gone.length, 'no longer in Recovery'],
    [part.skipped.length, 'skipped'],
    [part.failed.length, 'unverified'],
  ];
  return rows
    .filter(([n]) => n)
    .map(([n, word]) => n + ' ' + word)
    .join(' · ');
}
const notes = computed(() => openNotes(rows.value.map((row) => row.item)));
const facts = computed(() => beforeMoving(selection.value, settings.careAutoReleaseDays, binName.value));
const found = computed(
  () =>
    `QuireHut found ${bytes(groups.value.reduce((n, g) => n + g.bytes, 0))} in ${plural(groups.value.length, 'place')}. ` +
    'It selects only what rebuilds itself and no open program can be using.',
);
const undoUntil = computed(() => {
  const dates = parts.value.filter((p) => p.moved.length && p.expires).map((p) => p.expires!);
  return dates.length
    ? `You can undo this. Automatic release can delete what rebuilds itself from ${new Date(Math.min(...dates)).toLocaleDateString(undefined, { dateStyle: 'medium' })}.`
    : 'You can undo a move while the files are held here.';
});
// A lazy computed would keep the previous files until the next grouped review.
const itemsIn = shallowRef(new Map<string, CareItem[]>());
watchEffect(() => {
  const map = new Map<string, CareItem[]>();
  const grouped = stage.value === 'review' && !detailed.value;
  for (const { kind, item, allowed } of grouped ? rows.value : []) {
    if (!allowed) continue;
    const key = kind + '-' + item.source;
    const list = map.get(key);
    if (list) list.push(item);
    else map.set(key, [item]);
  }
  itemsIn.value = map;
});

const when = computed(() => new Date(checked.value).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' }));
const working = computed(() => stage.value === 'checking');
const moving = computed(() => parts.value.flatMap(({ kind, items }) => items.map((item) => ({ kind, item }))));
const reviewKey = ref(0);
watch(reviewScope, (ids) => {
  reviewKey.value++;
  if (ids && rows.value[0]) mode.value = rows.value[0].kind;
});
watch(stage, (next) => {
  if (next !== 'review' && next !== 'checking') reviewScope.value = null;
  if (next !== 'finished') close();
  emit('active', next !== 'welcome');
});
watch([stage, reviewScope], async ([next]) => {
  await nextTick();
  if (!props.context.visible || next !== stage.value) return;
  title.value?.focus({ preventScroll: true });
  const panel = title.value?.closest('[role=tabpanel]');
  if (panel) panel.scrollTop = 0;
});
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
  const first = coverageGaps(plan, id === 'cleanup' ? d.folders : undefined)[0]?.rows[0];
  return first
    ? first.name + ' · ' + first.words
    : id === 'cleanup'
      ? 'Build folder check unavailable.'
      : 'Recent list setting unavailable.';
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
  choice.value = undefined;
}
function remove() {
  if (!choice.value) return;
  const { action, index, batch, items } = choice.value;
  const part = parts.value[index];
  const current = part && (action === 'discard' ? releasable(part) : part.moved);
  if (
    !current ||
    part?.batch !== batch ||
    current.length !== items.length ||
    items.some((item, i) => item.id !== current[i]?.id)
  ) {
    close();
    message.value = 'The files changed. Review what is still held before trying again.';
    return;
  }
  const token = action === 'trash' ? '' : batchNeedsDelete.value ? word.value : 'CONFIRM';
  if (action === 'discard' && batchNeedsDelete.value && token !== 'DELETE') return;
  void finish(index, action, token);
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
const retryGroups = computed(() => (['cleanup', 'privacy', 'folders'] as const).filter((kind) => incomplete(data.value[kind])));
const activeApps = computed(() => (data.value.performance?.entries ?? []).filter((entry) => entry.quitToken));
const inUse = computed(() =>
  coverageGaps(...retryGroups.value.map((kind) => data.value[kind])).some((g) => g.state === 'in-use'),
);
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
        : 'Check before moving to Recovery.'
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
const status: Record<string, string> = {
  moved: 'Moved',
  skipped: 'Left in place',
  stopped: 'Left in place',
  'in-use': 'Left in place',
  ask: 'Left in place',
  unverified: 'Not verified',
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
    <h2 ref="title" tabindex="-1" role="status">
      {{ onHold ? 'Waiting for your export or recording' : retrying ? 'Checking ' + labels[retrying] : steps[current.id] }}
    </h2>
    <p v-if="onHold">The check goes on by itself afterwards. {{ finished.length }} of 6 checks are done and stay.</p>
    <p v-else>{{ inLine ? 'One part waits until another reading has finished.' : fact }}</p>
    <ol v-if="!retrying">
      <li v-for="card in cards" :key="card.id" :class="{ now: card.id === current.id, done: finished.includes(card.id) }">
        <CareIcon :name="rooms[card.id][1]" /><span class="sr">{{ rooms[card.id][0] }}</span
        >{{ finished.includes(card.id) ? 'Done' : card.id === current.id ? 'Now' : 'Next' }}
      </li>
    </ol>
    <button type="button" class="btn" data-testid="sc-stop-check" @click="run.stopCheck">Stop</button>
  </div>
  <div v-else-if="stage === 'results'" class="report" data-testid="sc-results">
    <div class="care-actions">
      <div class="grow">
        <h2 tabindex="-1" ref="title">{{ primary }}</h2>
        <details v-if="summary.partial" class="partial">
          <summary>Not fully checked · {{ when }}</summary>
          <p v-for="card in cards.filter((c) => c.partial)" :key="card.id">{{ rooms[card.id][0] }} · {{ gap(card.id) }}</p>
        </details>
        <p v-else-if="!aged">Checked {{ when }} · Your own files stay.</p>
        <p v-if="aged" role="status">This reading from {{ when }} is out of date. Files are checked again before they move.</p>
        <p v-if="unsuggested && !amount" data-testid="sc-unsuggested">
          Nothing is selected for you. What was found needs your decision. Keeping everything is fine.
        </p>
      </div>
      <button class="scene-cta" data-testid="sc-review-groups" @click="stage = 'review'">
        {{ amount ? 'Review ' + bytes(amount) : available ? 'Review files' : retryGroups.length ? 'Review gaps' : 'See details' }}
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
  <div v-if="stage === 'review'" class="care-panel plan">
    <div class="care-actions head">
      <button type="button" class="btn" @click="stage = 'results'">‹ Results</button>
      <h2 class="grow" tabindex="-1" ref="title">{{ reviewScope ? 'Review Hidden Space' : 'Choose what to move' }}</h2>
      <button type="button" class="btn" @click="detailed = !detailed">{{ detailed ? 'Show groups' : 'Individual files' }}</button>
    </div>
    <div class="choices">
      <div v-if="reviewScope" class="care-note">
        Only matching groups are shown. Nothing else will move.
        <button type="button" class="btn" @click="reviewScope = null">Show all groups</button>
      </div>
      <p v-if="aged" class="care-note" role="status">
        This reading from {{ when }} is out of date. Files are checked again before they move.
      </p>
      <p v-if="!groups.length" class="care-note">
        No eligible files in the places checked. {{ retryGroups.length ? 'Review the gaps below.' : 'Nothing needs to move.' }}
      </p>
      <p v-else-if="unsuggested && !selection.length" class="care-note" data-testid="sc-unsuggested">
        Nothing is selected for you. {{ found }} Tick what you no longer need. Keeping everything is fine too.
      </p>
      <p v-for="n in notes" :key="n.program" class="care-note" data-testid="sc-open-program">
        {{ n.words }} {{ n.builds ? 'Its caches and build folders are not selected.' : 'Its caches are not selected.' }}
      </p>
      <template v-if="!detailed">
        <PlanGroup
          v-for="g in groups"
          :key="g.key"
          v-model="keys"
          :group="g"
          :items="itemsIn.get(g.key) ?? []"
          :icon="icons[g.kind]"
          :label="labels[g.kind]"
          :words="itemsIn.get(g.key)?.[0]?.decision?.reason ?? ''"
          @toggle="localPlan.toggle(g.key)"
          @ignore="ignore(g.name)"
        />
      </template>
      <template v-else>
        <div class="care-actions">
          <button
            v-for="kind in ['cleanup', 'privacy', 'copies', 'leftovers', 'project', 'folders'] as const"
            v-show="data[kind] && (!reviewScope || groups.some((g) => g.kind === kind))"
            :key="kind"
            type="button"
            class="btn"
            :aria-pressed="mode === kind"
            @click="mode = kind"
          >
            {{ labels[kind] }}
          </button>
        </div>
        <CheckReview
          :key="mode + reviewKey"
          :mode="mode"
          :rows="rows"
          :plan="data[mode] ?? null"
          v-model="keys"
          @ignore="ignore"
        />
      </template>
      <CacheCoverage v-if="!reviewScope" :drive="context.drive" :plans="[data.cleanup, data.privacy, data.folders]" />
      <div v-if="!reviewScope && retryGroups.length" class="care-card">
        <h3>Check again</h3>
        <p v-if="inUse">Save your work and close the app. Recheck before moving files. Reopen the app yourself afterwards.</p>
        <details v-if="inUse && activeApps.length">
          <summary>Ask a running app to close</summary>
          <p>Choose the app yourself. Answer any prompts in its window.</p>
          <div class="care-actions" v-for="app in activeApps" :key="app.quitToken">
            <bdi>{{ app.name }}</bdi>
            <QuitApp :token="app.quitToken!" :name="app.name" :disabled="changing" />
          </div>
        </details>
        <p class="hint">Choose files again in the group you recheck. Other groups keep your choices.</p>
        <div class="care-actions">
          <button
            v-for="kind in retryGroups"
            :key="kind"
            type="button"
            class="btn"
            :disabled="changing"
            :data-testid="'sc-retry-' + kind"
            @click="
              mode = kind;
              start(undefined, kind);
            "
          >
            Recheck {{ labels[kind] }}
          </button>
        </div>
      </div>
      <details v-if="summary.partial" class="care-card">
        <summary>What could not be checked?</summary>
        <p v-for="card in cards.filter((c) => c.partial)" :key="card.id">{{ card.title }} · {{ gap(card.id) }}</p>
      </details>
    </div>
    <section class="care-card confirm" aria-label="Before you confirm">
      <h3 role="status">
        {{ selection.length ? plural(selection.length, 'item') + ' · ' + bytes(amount) : 'Nothing selected' }}
      </h3>
      <dl v-if="selection.length" class="facts" tabindex="0" data-testid="sc-plan-facts">
        <template v-for="f in facts" :key="f.id">
          <dt>{{ f.title }}</dt>
          <dd>{{ f.words }}</dd>
        </template>
      </dl>
      <p v-else class="facts hint">
        {{
          groups.length
            ? 'Tick a group to see what would happen. Nothing changes before you confirm.'
            : 'You can return to results without changing anything.'
        }}
      </p>
      <label v-if="needsClosed" class="row"
        ><input type="checkbox" v-model="confirmed" data-testid="sc-check-closed" />
        <span>I’ve closed {{ everyName(toClose) }}.</span></label
      >
      <div class="care-actions">
        <button
          type="button"
          class="btn primary grow"
          :disabled="!selection.length || changing || (needsClosed && !confirmed)"
          data-testid="sc-check-apply"
          @click="apply"
        >
          {{ selection.length ? 'Move ' + bytes(amount) + ' to Recovery' : 'Move to Recovery' }}
        </button>
        <button type="button" class="btn quiet" :disabled="!selection.length" @click="clearShown">Clear selection</button>
      </div>
    </section>
  </div>
  <div v-if="stage === 'moving'" class="care-card">
    <h2 ref="title" tabindex="-1">Moving to Recovery…</h2>
    <p>
      {{ plural(moving.length, 'item') }} · {{ bytes(total(moving.map((row) => row.item))) }}. You can use another tab meanwhile.
    </p>
    <IdleQuestion v-if="idle.question.value" :question="idle.question.value" @answer="idle.answer" />
    <div class="care-actions">
      <progress class="grow" :value="progress.size" :max="moving.length" aria-label="Completed items" />
      <button type="button" class="btn" data-testid="sc-moving-stop" @click="stopMoves()">Stop</button>
    </div>
    <ul class="care-list scroll chosen" aria-label="Files in this plan" tabindex="0">
      <li
        v-for="row in moving.slice(page * 80, page * 80 + 80)"
        :key="row.item.id"
        :class="{ completed: progress.get(row.item.id) === 'moved' }"
      >
        <CareIcon :name="icons[row.kind]" />
        <bdi class="grow">{{ row.item.source }} · {{ row.item.name }}</bdi>
        {{ status[progress.get(row.item.id) ?? ''] ?? 'Waiting' }}
      </li>
    </ul>
    <div v-if="moving.length > 80" class="care-actions">
      <button type="button" class="btn" :disabled="!page" @click="page--">Previous</button> Page {{ page + 1 }} of
      {{ Math.ceil(moving.length / 80) }}
      <button type="button" class="btn" :disabled="(page + 1) * 80 >= moving.length" @click="page++">Next</button>
    </div>
  </div>
  <div v-if="stage === 'stopped'" class="care-card state" role="status">
    <AppIcon name="history" :size="36" />
    <h2 ref="title" tabindex="-1">Check cancelled</h2>
    <p>No files changed.</p>
    <div class="care-actions">
      <button class="btn primary" type="button" @click="start()">Check again</button
      ><button type="button" class="btn" @click="leave()">Done</button>
    </div>
  </div>
  <template v-if="stage === 'finished'">
    <div class="care-card receipt" data-testid="sc-receipt">
      <div class="care-actions">
        <CareIcon name="overview" class="settle" />
        <div class="grow">
          <h2 tabindex="-1" ref="title" data-testid="sc-check-finished">{{ headline }}</h2>
          <p v-if="space" role="status">{{ spaceWords(space, binName).summary }}</p>
          <p v-if="itemsOf('moved').length">{{ undoUntil }}</p>
        </div>
        <button
          v-if="parts.filter((p) => p.moved.length).length > 1"
          type="button"
          :disabled="changing || pendingAll"
          @click="undoAll"
          class="btn primary"
        >
          Undo all moves
        </button>
        <button v-if="pending" type="button" class="btn" data-testid="sc-receipt-stop" @click="stopMoves()">Stop</button>
        <button class="btn" type="button" :disabled="changing" @click="openRecovery">Open Recovery</button>
        <button class="btn" type="button" :disabled="changing" @click="leave()">Done</button>
      </div>
      <dl class="tally">
        <div v-for="row in tally" :key="row.name">
          <dt>{{ row.name }}</dt>
          <dd>
            {{ row.size }} <span class="hint">{{ plural(row.count, 'item') }}</span>
          </dd>
        </div>
        <div v-if="space" class="free" data-testid="sc-free-space">
          <dt>Free space on this drive, measured</dt>
          <dd>{{ spaceWords(space, binName).reading }}</dd>
          <dd class="hint">{{ spaceWords(space, binName).why }}</dd>
        </div>
      </dl>
    </div>
    <article v-for="(part, i) in parts" :key="part.kind" class="care-card" data-testid="sc-check-outcome">
      <h3>{{ labels[part.kind] }}</h3>
      <p role="status">{{ counts(part) }}</p>
      <div v-for="g in leftGroups(part, binName)" :key="g.key" class="care-note" data-testid="sc-left">
        <strong>{{ g.title }}</strong>
        <p>{{ g.words }}</p>
      </div>
      <div v-if="part.trashed.length" class="care-actions">
        <button type="button" class="btn" data-testid="sc-open-trash" :disabled="changing" @click="openTrash">
          <AppIcon name="trash" :size="16" />Open {{ binName }}
        </button>
      </div>
      <details @toggle="toggleDetails(i)">
        <summary>See details</summary>
        <ul v-if="detailsOpen.has(i)" class="care-list">
          <li v-for="item in part.items" :key="item.id">
            <span class="grow">{{ item.source }} · {{ item.name }}</span
            >{{ bytes(item.bytes) }} ·
            {{
              part.moved.includes(item)
                ? 'In Recovery'
                : part.restored.includes(item)
                  ? 'Restored'
                  : part.discarded.includes(item)
                    ? 'Deleted'
                    : part.trashed.includes(item)
                      ? 'In ' + binName
                      : part.gone.includes(item)
                        ? 'No longer in Recovery'
                        : part.skipped.includes(item)
                          ? 'Skipped'
                          : 'Unverified'
            }}
          </li>
        </ul>
      </details>
      <div v-if="part.moved.length && part.batch" class="care-actions">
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
          :disabled="changing"
          v-if="(part.kind === 'cleanup' || part.kind === 'privacy') && releasable(part).length"
          data-testid="sc-check-delete"
          @click="choice = { action: 'discard', index: i, batch: part.batch, items: releasable(part) }"
        >
          Permanently delete {{ plural(releasable(part).length, 'held cache item') }}…
        </button>
        <button
          type="button"
          class="btn"
          :disabled="changing || part.moved.some((item) => protectedSource(item.source, settings.careIgnored))"
          v-if="part.kind !== 'cleanup' && part.kind !== 'privacy'"
          data-testid="sc-check-trash"
          @click="choice = { action: 'trash', index: i, batch: part.batch, items: part.moved }"
        >
          <AppIcon name="trash" :size="16" />Move to {{ binName }} · {{ bytes(total(part.moved)) }}
        </button>
      </div>
    </article>
  </template>
  <IdleQuestion v-if="stage !== 'moving' && idle.question.value" :question="idle.question.value" @answer="idle.answer" />
  <p v-if="message" role="alert" class="care-note">{{ message }}</p>
  <ModalDialog v-if="discard && context.visible" title="Permanently delete held caches?" @close="close">
    <p>
      {{ plural(discard.items.length, 'item') }} · {{ exact(total(discard.items)) }}. You cannot undo this. The increase in free
      space may differ.
      {{
        batchNeedsDelete
          ? 'Some files cannot be recreated. You may lose unsaved work, diagnostic records or downloads needed offline.'
          : 'These files rebuild themselves when the app or browser runs again.'
      }}
    </p>
    <ul class="care-list scroll chosen" tabindex="0">
      <li v-for="item in discard.items" :key="item.id">{{ item.source }} · {{ item.name }} · {{ bytes(item.bytes) }}</li>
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
        Delete permanently
      </button>
    </div>
  </ModalDialog>
  <ModalDialog v-if="trash && context.visible" :title="'Move to ' + binName + '?'" @close="close">
    <p>
      {{ plural(trash.items.length, 'item') }} · {{ exact(total(trash.items)) }}.
      {{
        parts[trash.index]?.kind === 'copies'
          ? 'Your verified kept original stays in place. You can still restore moved copies from ' + binName + '.'
          : 'You can restore these files from ' + binName + '.'
      }}
      Space comes back only when you empty {{ binName }}. QuireHut never empties it.
    </p>
    <ul class="care-list scroll chosen" tabindex="0">
      <li v-for="item in trash.items" :key="item.id">{{ item.source }} · {{ item.name }} · {{ bytes(item.bytes) }}</li>
    </ul>
    <div class="care-actions">
      <button type="button" class="btn" @click="close">Cancel</button
      ><button type="button" class="btn primary" data-testid="sc-trash-confirm" :disabled="changing" @click="remove">
        Move to {{ binName }}
      </button>
    </div>
  </ModalDialog>
  <CarePreferences v-if="prefs && context.visible" :page="prefs" @close="prefs = undefined" />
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
.care-panel.plan {
  grid-template-columns: minmax(0, 1.7fr) minmax(290px, 1fr);
  align-items: start;
}
.plan .head {
  grid-column: 1 / -1;
}
.plan h2 {
  font-size: clamp(22px, 2.4cqw, 34px);
}
.choices {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  min-width: 0;
  container-type: inline-size;
}
.confirm {
  position: sticky;
  top: 0;
  max-height: 78cqh;
  grid-template-rows: auto minmax(0, 1fr);
  background: var(--edge) !important;
}
.confirm h3 {
  font: 600 20px/1.2 var(--display);
}
.facts {
  overflow: auto;
  font-size: 14px;
  line-height: 1.4;
}
.facts dt {
  font-weight: 600;
}
.facts dd {
  margin: 0 0 6px;
  color: var(--muted);
}
.confirm .row {
  display: flex;
  align-items: center;
  gap: 10px;
  cursor: pointer;
}
.confirm .row input {
  width: 20px;
  height: 20px;
  flex: none;
}
.confirm .btn.grow {
  justify-content: center;
}
.receipt ~ article {
  margin-top: 12px;
}
.receipt h2 {
  font-size: clamp(24px, 2.9cqw, 42px);
}
.settle {
  width: min(11cqw, 110px);
  animation: care-rise 0.46s both;
}
.tally {
  display: flex;
  flex-wrap: wrap;
  gap: 12px 32px;
}
.tally dt {
  font-size: 13px;
  color: var(--muted);
}
.tally dd {
  font-size: 18px;
  font-variant-numeric: tabular-nums;
}
.tally .free {
  flex-basis: 100%;
}
.tally .hint {
  font-size: 13px;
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
@container care (max-height: 700px) {
  .confirm {
    max-height: 82cqh;
    gap: 7px;
  }
  .facts {
    font-size: 13px;
    line-height: 1.35;
  }
  .facts dd {
    margin-bottom: 4px;
  }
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
  .care-panel.plan {
    grid-template-columns: minmax(0, 1fr);
  }
  .confirm {
    position: static;
    max-height: none;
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
