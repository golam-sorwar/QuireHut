<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue';
import { isRunning, tabs, working, settings, saveSettings, savingSettings } from '@/lib/store';
import { appSummary, builtIn, sourceGap } from '@/lib/system-care/apps/summary';
import type { Finding } from '@/lib/system-care/apps/inventory';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { CareActivity } from '@/bindings/CareActivity';
import { appView, groupApps, versionsKey, remainingData, type AppView } from '@/lib/system-care/apps/profile';
import { differences, loginMatches, matchingProcesses, observed, type Difference } from '@/lib/system-care/apps/insights';
import NativeAppIcon from '@/components/system-care/NativeAppIcon.vue';
import AppComparison from './AppComparison.vue';
import BehindScenes from './BehindScenes.vue';
import AppWatch from './AppWatch.vue';
import AppInsight from './AppInsight.vue';
import AppIcon from '@/components/AppIcon.vue';
import CareHero from '@/components/system-care/CareHero.vue';
import { call } from '@/lib/bridge';
import { bytes, plural } from '@/lib/format';
import {
  compareInventory,
  startupFirst,
  canTryLogin,
  startTrial,
  trialEvidence,
  trialNotes,
  type LoginTrial,
  coverage,
  evidence,
  matchingEntries,
  nextStep,
  scope,
  type InventoryFilter,
  type Scope,
} from '@/lib/system-care/apps/inventory';
import CareTasks from '../CareTasks.vue';
import BatchRemoval from './BatchRemoval.vue';
import RemovalReview from './RemovalReview.vue';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';

const emit = defineEmits<{ request: [request: SystemCareRequest] }>();
const props = defineProps<{ context: SystemCareContext }>();
const now = shallowRef<AppsInventory | null>(null);
const before = shallowRef<AppsInventory | null>(null);
const loading = ref(false);
const error = ref('');
const opening = ref(false);
const handoff = ref('');
const destinations = computed(() => {
  switch (props.context.snapshot?.platform) {
    case 'macos':
      return { apps: 'Applications', startup: 'Login Items' };
    case 'windows':
      return { apps: 'Installed apps', startup: 'Startup apps' };
    case 'linux':
      return { apps: 'App launchers', startup: 'Autostart folder' };
    default:
      return null;
  }
});
let request = 0;
const task = ref('');
const query = ref('');
const filter = ref<InventoryFilter>('all');
const area = ref<Scope>('all');
const offset = ref(0);
const selected = ref<number>();
const pageSize = 36;
const sort = ref<'name' | 'size' | 'opened'>('name');
const summary = computed(() => appSummary(now.value));
const measured = reactive(new Map<string, number | null>());
const workingHere = computed(() => props.context.busy || working.value > 0 || tabs.some((tab) => isRunning(tab)));
const loadingFacts = ref(false);
const appGroups = [
  ['all', 'All'],
  ['large', 'Large'],
  ['older', 'Not opened lately'],
  ['store', 'Stores'],
  ['web', 'Web apps'],
  ['games', 'Games'],
  ['other', 'Found elsewhere'],
  ['system', 'Came with the computer'],
  ['intel', 'Intel'],
] as const;
const displayGroups = computed(() =>
  appGroups.filter(
    ([id]) =>
      !['games', 'system', 'intel'].includes(id) ||
      appView(
        findings.value.filter((r) => r.current && r.source.kind === 'app'),
        id,
        now.value?.observedAt ?? 0,
        new Set(),
      ).length,
  ),
);
const size = (row: Finding) => row.entry.sizeBytes ?? measured.get(row.entry.token);
function sizeLabel(row: Finding) {
  const amount = size(row);
  return amount
    ? bytes(amount)
    : row.entry.measure && loadingFacts.value && !measured.has(row.entry.token)
      ? 'Measuring…'
      : 'Size unknown';
}
function stateLabel(row: Finding) {
  switch (row.entry.login) {
    case 'enabled':
      return 'On';
    case 'disabled':
      return 'Off';
    case 'hidden':
      return 'Hidden';
    default:
      return 'Status unknown';
  }
}
watch(now, () => measured.clear(), { flush: 'sync' });
watch([now, task, () => props.context.visible, workingHere], async ([snapshot, mode, visible, busy], _, onCleanup) => {
  if (!snapshot || mode !== 'app' || !visible || busy) return;
  const tokens = [
    ...new Set(
      snapshot.sources
        .filter((s) => s.kind === 'app')
        .flatMap((s) => s.entries.filter((e) => e.measure && !measured.has(e.token)).map((e) => e.token)),
    ),
  ];
  if (!tokens.length) return;
  let current = true;
  loadingFacts.value = true;
  onCleanup(() => {
    current = false;
    loadingFacts.value = false;
  });
  for (let i = 0; i < tokens.length && current; i += 8) {
    const batch = tokens.slice(i, i + 8);
    try {
      const facts = await call('careAppFacts', { tokens: batch });
      if (!current) return;
      for (const token of batch) measured.set(token, facts.find((f) => f.token === token)?.sizeBytes ?? null);
    } catch {
      break;
    }
  }
  if (current) loadingFacts.value = false;
});
const findings = computed(() => (now.value ? compareInventory(now.value, before.value) : []));
const focused = computed(() =>
  task.value === 'all' || task.value === 'watch'
    ? findings.value
    : findings.value.filter((row) => row.source.kind === task.value),
);
const pages = [
  { id: 'overview', label: 'Overview', icon: 'info' },
  { id: 'files', label: 'Files', icon: 'folder' },
  { id: 'startup', label: 'Startup', icon: 'play' },
  { id: 'remove', label: 'Remove', icon: 'trash' },
] as const;
const areaTab = ref<(typeof pages)[number]['id']>('overview');
const grouping = ref<AppView>('all');
const loginState = ref('All');
const loginGroups = computed(() => {
  const counts = new Map<string, number>();
  for (const row of matchingEntries(focused.value, query.value, 'startup', area.value)) {
    const key = stateLabel(row);
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return ['On', 'Off', 'Hidden', 'Status unknown']
    .filter((label) => counts.has(label))
    .map((label) => ({ label, count: counts.get(label) }));
});
const leftBehind = ref(false);
const remaining = computed(() => remainingData(findings.value));
const login = computed(() => loginMatches(findings.value));
// Resolve only explicit, unambiguous owner evidence. A display-name guess
// must not borrow another application's artwork or imply it is enabled.
const ownerIcons = computed(() => {
  const owners = new Map<string, string>();
  for (const row of findings.value) {
    if (!row.current || row.source.kind !== 'app') continue;
    owners.set(row.name, owners.has(row.name) ? '' : row.entry.token);
  }
  return owners;
});
const ownedLogin = computed(() => {
  const row = active.value;
  if (!row || ownerIcons.value.get(row.name) !== row.entry.token) return [];
  return findings.value.filter((item) => item.current && item.source.kind === 'startup' && item.entry.owner === row.name);
});
const hasPublisher = computed(() => focused.value.some((row) => row.current && !!row.entry.publisher));
const hasSize = computed(() => focused.value.some((row) => row.current && !!row.entry.sizeBytes));
const hasDate = computed(() => focused.value.some((row) => row.current && !!row.entry.lastOpened));
const difference = ref<Difference>();
const changeRows = computed(() => matchingEntries(focused.value, query.value, 'changes', area.value));
const delta = computed(() => differences(changeRows.value));
const filtered = computed(() => {
  if (filter.value !== 'changes') {
    const rows = matchingEntries(focused.value, query.value, filter.value, area.value);
    if (filter.value === 'app') {
      const sized =
        sort.value === 'size' || grouping.value === 'large'
          ? rows.map((row) => {
              const value = size(row);
              return value ? { ...row, entry: { ...row.entry, sizeBytes: value } } : row;
            })
          : rows;
      return groupApps(appView(sized, grouping.value, now.value?.observedAt ?? 0, login.value), sort.value);
    }
    if (filter.value === 'startup')
      return startupFirst(loginState.value === 'All' ? rows : rows.filter((row) => stateLabel(row) === loginState.value));
    if (filter.value === 'data' && leftBehind.value) return rows.filter((r) => remaining.value.has(r.id));
    return rows;
  }
  return difference.value ? changeRows.value.filter((row) => row.change === difference.value) : changeRows.value;
});
const sample = shallowRef<CareActivity | null>(null);
const onlyActivity = ref(false);
const matched = computed(() => matchingProcesses(filtered.value, sample.value));
const results = computed(() => (onlyActivity.value ? matched.value : filtered.value));
const list = ref<HTMLElement>();
const page = computed(() => results.value.slice(0, offset.value + pageSize));
function moreRows() {
  const el = list.value;
  if (el && page.value.length < results.value.length && el.scrollTop + el.clientHeight >= el.scrollHeight - 140)
    offset.value += pageSize;
}
const active = computed(() => page.value.find((row) => row.id === selected.value) ?? page.value[0]);
const versions = computed(() => {
  const row = active.value;
  return row?.current && row.source.kind === 'app'
    ? findings.value.filter((f) => f.current && f.source.kind === 'app' && versionsKey(f) === versionsKey(row))
    : [];
});
const detail = ref<HTMLElement>();
const detailApp = computed(() => active.value?.current && active.value.source.kind === 'app');
type Row = (typeof findings.value)[number];
function removable(row: Row) {
  return !!(
    row.current &&
    row.source.kind === 'app' &&
    row.entry.name &&
    !row.repeated &&
    !row.entry.viewOnly &&
    !builtIn(row.entry, row.source) &&
    row.entry.category !== 'helper' &&
    !/quirehut|foliofern/i.test(row.entry.name) &&
    !['System applications', 'Utilities'].includes(row.source.label)
  );
}
const reviewable = computed(() => !!active.value && removable(active.value) && versions.value.length === 1);
const several = ref(false);
const together = computed(() =>
  findings.value
    .filter(removable)
    .map((row) => ({ token: row.entry.token, name: row.name }))
    .sort((a, b) => a.name.localeCompare(b.name)),
);
watch([now, () => active.value?.id], () => (areaTab.value = 'overview'), { flush: 'sync' });
const measuring = ref(false);
const activityError = ref(false);
let reading = 0;
function filterActivity(enabled: boolean) {
  const id = active.value?.id;
  onlyActivity.value = enabled;
  const index = results.value.findIndex((row) => row.id === id);
  offset.value = index < 0 ? 0 : Math.floor(index / pageSize) * pageSize;
  selected.value = index < 0 ? undefined : id;
}
function clearActivity() {
  reading++;
  if (onlyActivity.value) filterActivity(false);
  sample.value = null;
  measuring.value = activityError.value = false;
}
async function measure() {
  if (!now.value || measuring.value || props.context.busy || loading.value || !props.context.visible) return;
  clearActivity();
  measuring.value = true;
  const id = reading;
  try {
    const activity = await call('careActivity');
    if (id === reading) sample.value = activity;
  } catch {
    if (id === reading) activityError.value = true;
  } finally {
    if (id === reading) measuring.value = false;
  }
}
function inspectHelper(entry: Finding['entry']) {
  const match = findings.value.find((row) => row.current && row.entry === entry);
  if (match) void inspect(match.id);
}
async function inspect(id: number) {
  if (!now.value || loading.value || props.context.busy || !props.context.visible) return;
  task.value = 'all';
  query.value = '';
  area.value = filter.value = 'all';
  onlyActivity.value = false;
  const index = results.value.findIndex((entry) => entry.id === id);
  if (index < 0) return;
  offset.value = Math.floor(index / pageSize) * pageSize;
  selected.value = id;
  await nextTick();
  list.value?.querySelector('[aria-pressed=true]')?.scrollIntoView?.({ block: 'nearest' });
  detail.value?.focus();
}
const coverageSources = computed(
  () => now.value?.sources.filter((s) => task.value === 'all' || task.value === 'watch' || task.value === s.kind) ?? [],
);
const gaps = computed(() => coverageSources.value.filter(sourceGap).length);
const answer = computed(() => {
  const count = task.value === 'app' ? summary.value.apps : summary.value.startup;
  const limited = gaps.value > 0 || task.value === 'startup';
  const known = coverageSources.value.some((s) => s.entries.length || s.state === 'checked');
  if (!known || (!count && gaps.value)) return 'Count unknown';
  if (!count) return task.value === 'startup' ? 'No login entries seen' : 'No additional apps seen';
  return (
    (limited ? 'At least ' : '') + (task.value === 'app' ? plural(count, 'app') : plural(count, 'login entry', 'login entries'))
  );
});
const changes = computed(() => focused.value.filter((r) => r.change).length);

const kinds = [
  {
    key: 'app',
    icon: 'apps',
    label: 'Apps & launchers',
    title: 'Your apps',
    hint: 'See sizes, last use and options for each app.',
  },
  {
    key: 'startup',
    icon: 'play',
    label: 'Startup',
    title: 'What opens at login?',
    hint: 'Check what may start when you sign in.',
  },
  { key: 'background', icon: 'layers', label: 'Background', title: 'Background apps', hint: 'Review helpers and services.' },
  { key: 'data', icon: 'folder', label: 'Data matches', title: 'Leftover files', hint: 'Find folders with a matching app name.' },
] as const;
// The hero opens the complete inventory. Each card narrows the same reading to one task.
const tasks = [
  { id: 'all', title: 'Local apps', hint: 'Review apps and startup entries.', icon: 'apps', hidden: true },
  { id: 'behind', title: 'Behind the scenes', hint: 'Understand helpers, old versions and hidden settings.', icon: 'layers' },
  ...kinds.map(({ key: id, title, hint, icon }) => ({ id, title, hint, icon })),
  {
    id: 'watch',
    title: 'Watch an installation',
    hint: 'Compare apps, login items and helpers before and after setup.',
    icon: 'history',
  },
  { id: 'compare', title: 'Compare apps', hint: 'Spot shared helpers and data before uninstalling.', icon: 'compare' },
  { id: 'about', title: 'About QuireHut', hint: 'Check startup settings and saved work.', icon: 'desktop' },
] as const;
const installation = shallowRef<AppsInventory | null>(null);
const changesReady = ref(false);
const lastInstall = shallowRef<AppsInventory | null>(null);
const trial = ref<LoginTrial>();
const trialState = computed(() => (trial.value && now.value ? trialEvidence(trial.value, now.value) : 'pending'));
function showComparison(inventory: AppsInventory) {
  if (!installation.value || task.value !== 'watch' || !props.context.visible) return;
  if (inventory.observedAt <= installation.value.observedAt) {
    error.value = 'This reading predates the first check. Start over.';
    return;
  }
  clearActivity();
  error.value = '';
  lastInstall.value = now.value = inventory;
  before.value = installation.value;
  changesReady.value = true;
  filter.value = 'changes';
}
function tryLogin() {
  const row = active.value;
  if (!row || !canTryLogin(row) || !props.context.visible || loading.value || props.context.busy || opening.value || trial.value)
    return;
  if (now.value) trial.value = startTrial(row, now.value);
}
const current = computed(() => findings.value.filter((row) => row.current));
const totals = computed(() =>
  kinds.map((kind) => ({
    ...kind,
    count: kind.key === 'app' ? summary.value.apps : current.value.filter((row) => row.source.kind === kind.key).length,
    partial:
      (kind.key === 'startup' && summary.value.startup > 0) ||
      now.value?.sources.some((s) => s.kind === kind.key && sourceGap(s)),
    available: now.value?.sources.some((s) => s.kind === kind.key && (s.state === 'checked' || s.entries.length)),
  })),
);

function choose(kind: InventoryFilter) {
  query.value = '';
  area.value = 'all';
  filter.value = filter.value === kind ? 'all' : kind;
}

function stop() {
  clearActivity();
  request++;
  loading.value = opening.value = false;
  handoff.value = '';
}

const dismissed = ref(false);
function clear(dismiss = true) {
  dismissed.value = dismiss;
  stop();
  if (task.value !== 'about' || !props.context.visible) task.value = '';
  installation.value = lastInstall.value = null;
  trial.value = undefined;
  changesReady.value = false;
  now.value = before.value = null;
  query.value = error.value = '';
  area.value = filter.value = 'all';
}

async function showApp(token: string) {
  if (
    !props.context.visible ||
    loading.value ||
    props.context.busy ||
    opening.value ||
    token !== active.value?.entry.revealToken ||
    !detailApp.value
  )
    return;
  const id = ++request;
  opening.value = true;
  error.value = '';
  try {
    await call('careAppReveal', { token });
  } catch {
    if (id === request && active.value?.entry.revealToken === token)
      error.value = 'The location changed or is unavailable. Check your apps again.';
  } finally {
    if (id === request) opening.value = false;
  }
}
async function manage(startup: boolean) {
  if (!now.value || !destinations.value || opening.value || loading.value || props.context.busy || !props.context.visible) return;
  const id = ++request;
  const label = startup ? destinations.value.startup : destinations.value.apps;
  opening.value = true;
  error.value = '';
  handoff.value = 'Opening ' + label + '…';
  try {
    await call('careManage', { startup });
    if (id === request) handoff.value = 'Requested ' + label + '. Recheck here after making changes.';
  } catch {
    if (id === request) {
      handoff.value = '';
      error.value = 'Could not open ' + label + '. Check it manually on this computer.';
    }
  } finally {
    if (id === request) opening.value = false;
  }
}

async function check(step?: 'before' | 'after') {
  if (loading.value || opening.value || props.context.busy || !props.context.visible) return;
  const id = ++request;
  clearActivity();
  loading.value = true;
  error.value = handoff.value = '';
  try {
    const inventory = await call('careApps');
    if (id !== request) return;
    if (step === 'after') return showComparison(inventory);
    if (step === 'before') {
      installation.value = inventory;
      lastInstall.value = null;
      changesReady.value = false;
      before.value = null;
      filter.value = 'all';
    } else before.value = now.value;
    now.value = inventory;
  } catch {
    if (id === request) error.value = 'Could not check apps. Try again. Any earlier reading is unchanged.';
  } finally {
    if (id === request) loading.value = false;
  }
}

watch(
  [query, filter, area, now],
  () => {
    difference.value = undefined;
    loginState.value = 'All';
  },
  { flush: 'sync' },
);
watch(
  [query, filter, area, now, difference, grouping, leftBehind, loginState],
  () => {
    offset.value = 0;
    selected.value = undefined;
    if (list.value) list.value.scrollTop = 0;
  },
  { flush: 'sync' },
);
watch(
  () => props.context.tabId,
  () => clear(false),
);
watch(() => props.context.revision, stop, { flush: 'sync' });
watch(
  () => props.context.visible,
  () => {
    // Cancel pending system requests. Completed inventory belongs to this tab, independently of a folder grant.
    if (!props.context.visible) stop();
    else if (task.value && task.value !== 'about' && task.value !== 'watch' && !now.value && !dismissed.value) void check();
  },
);
watch(
  () => props.context.busy,
  (busy) => {
    if (
      !busy &&
      props.context.visible &&
      task.value &&
      task.value !== 'about' &&
      task.value !== 'watch' &&
      !now.value &&
      !dismissed.value
    )
      void check();
  },
);
watch(
  [filter, now],
  () => {
    grouping.value = 'all';
    leftBehind.value = false;
  },
  { flush: 'sync' },
);
watch(
  task,
  (id) => {
    stop();
    query.value = error.value = '';
    area.value = 'all';
    selected.value = undefined;
    offset.value = 0;
    if (!id || id === 'about') return;
    if (id === 'watch') {
      changesReady.value = !!installation.value && !!lastInstall.value;
      if (changesReady.value) {
        now.value = lastInstall.value;
        before.value = installation.value;
        filter.value = 'changes';
      }
      return;
    }
    filter.value = kinds.find((kind) => kind.key === id)?.key ?? 'all';
    if (props.context.visible && !now.value && !dismissed.value && props.context.checkedApps) {
      now.value = props.context.checkedApps;
      sample.value = props.context.checkedActivity ?? null;
    }
    if (!now.value) void check();
  },
  { flush: 'sync' },
);
watch(
  () => props.context.checkedApps,
  (apps) => {
    dismissed.value = false;
    if (apps && !loading.value && task.value !== 'watch' && (!now.value || apps.observedAt > now.value.observedAt)) {
      before.value = now.value;
      now.value = apps;
    }
  },
  { flush: 'sync' },
);
watch(
  () => props.context.inventory,
  (kind) => {
    if (kind && props.context.visible) {
      task.value = kind;
      // Quick scan only keeps totals. Refresh this list before offering actions from that handoff.
      if (props.context.refreshInventory && now.value && !loading.value) void check();
    }
  },
  { immediate: true },
);
onBeforeUnmount(stop);
</script>

<template>
  <CareHero
    v-if="!task"
    kind="apps"
    title="Apps &amp; Startup"
    subtitle="Find apps and see what might start on its own."
    :value="totals.some((kind) => kind.available) ? current.length.toLocaleString() : '—'"
    caption="Entries in last check"
  >
    <button
      type="button"
      class="btn primary"
      data-testid="sc-apps-scan"
      :disabled="context.busy || !context.visible"
      @click="task = 'all'"
    >
      <AppIcon name="search" :size="17" />{{ now ? 'View results' : 'Review local apps' }}
    </button>
  </CareHero>
  <CareTasks
    :guided-task="context.guidedTask"
    v-model="task"
    section="Apps &amp; Startup"
    :items="tasks"
    :disabled="!task && (context.busy || !context.visible)"
  />
  <slot v-if="task === 'about'" name="about" />
  <BehindScenes
    v-else-if="task === 'behind' && context.visible"
    :context="context"
    :inventory="now"
    :loading="loading"
    :error="error"
    @request="emit('request', $event)"
    @refresh="check()"
    @inspect="inspectHelper"
  />
  <template v-else-if="task && (context.visible || task === 'compare')">
    <div class="care-actions">
      <span class="hint grow" role="status">
        <template v-if="loading">Checking apps and startup entries…</template>
        <template v-else-if="task === 'watch'">Compare the same locations before and after setup.</template>
        <template v-else-if="task === 'startup' || task === 'app'">
          <span class="answer" data-testid="sc-app-answer">{{ now ? answer : 'Checking…' }}</span>
          <span v-if="task === 'app' && summary.system"> · {{ summary.system }} built in</span>
        </template>
        <template v-else-if="task === 'background'"
          >These helpers can run in the background. Their current activity is unknown.</template
        >
        <template v-else-if="task === 'data'">A matching name alone cannot tell you whether files are safe to remove.</template>
        <template v-else-if="task === 'compare'">Compare apps without making changes.</template>

        <template v-else>Choose a category or search by name.</template>
      </span>
      <button v-if="loading" type="button" class="btn" @click="stop"><AppIcon name="pause" :size="16" />Stop review</button>
      <template v-else-if="task === 'watch'">
        <button
          type="button"
          class="btn"
          :class="{ primary: !installation }"
          data-testid="sc-install-before"
          :disabled="opening || context.busy"
          @click="check('before')"
        >
          {{ installation ? 'Start over' : 'Check before installing' }}
        </button>
        <button
          v-if="installation"
          type="button"
          class="btn primary"
          data-testid="sc-install-after"
          :disabled="opening || context.busy"
          @click="check('after')"
        >
          Compare after installing
        </button>
      </template>
      <button
        v-else
        type="button"
        class="btn"
        data-testid="sc-apps-scan"
        :disabled="opening || context.busy || !context.visible"
        @click="check()"
      >
        <AppIcon :name="now ? 'compare' : 'search'" :size="16" />{{ now ? 'Check for changes' : 'Review local apps' }}
      </button>
      <button
        v-if="now && !loading && ['all', 'app'].includes(task) && together.length > 1 && context.snapshot?.platform !== 'windows'"
        type="button"
        class="btn"
        data-testid="sc-apps-several"
        :disabled="opening || context.busy || !context.visible"
        @click="several = true"
      >
        <AppIcon name="trash" :size="16" />Remove several
      </button>
      <button v-if="now" type="button" class="btn quiet" @click="clear()"><AppIcon name="close" :size="16" />Clear review</button>
    </div>
    <BatchRemoval v-if="several && context.visible" :apps="together" @close="several = false" />
    <p v-if="error" role="alert" class="care-note">{{ error }}</p>
    <p v-if="task === 'watch'" class="care-note" role="status">
      <template v-if="!installation">Take a reading first. Then run the installer yourself and come back here.</template>
      <template v-else-if="!changesReady"
        >First reading at {{ new Date(installation.observedAt).toLocaleTimeString() }}. Compare once setup finishes.</template
      >
      <template v-else>
        {{ changes ? plural(changes, 'entry to review', 'entries to review') : 'No confirmed changes' }} since
        {{ new Date(installation.observedAt).toLocaleTimeString() }}.
        {{
          gaps || installation.sources.some((s) => s.state !== 'checked' || s.skipped)
            ? 'Coverage was incomplete.'
            : 'Only the listed locations were checked.'
        }}
        Other apps may have changed too.
      </template>
    </p>
    <AppWatch
      v-if="task === 'watch' && installation"
      :before="installation"
      :after="lastInstall"
      :rows="changesReady ? findings : []"
      :disabled="loading || opening || context.busy"
      @reading="showComparison"
    />
    <div v-if="!trial && task === 'startup' && settings.careLoginReminder" class="care-card" data-testid="sc-login-reminder">
      <h3>Did you miss the app you tried without?</h3>
      <p class="hint">Only the reminder was saved. Check your login settings to turn the app back on.</p>
      <div class="care-actions">
        <button
          v-if="destinations"
          type="button"
          class="btn"
          :disabled="opening || context.busy || loading"
          @click="manage(true)"
        >
          Review login settings
        </button>
        <button type="button" class="btn quiet" :disabled="!!savingSettings" @click="saveSettings({ careLoginReminder: false })">
          Dismiss reminder
        </button>
      </div>
    </div>
    <div v-if="trial && task === 'startup'" class="care-note" data-testid="sc-login-trial">
      <div class="care-actions">
        <h3 class="grow">
          Did you miss <bdi>{{ trial.name }}</bdi>?
        </h3>
        <button type="button" class="btn quiet" @click="trial = undefined">Dismiss</button>
      </div>
      <p class="hint"><AppIcon name="play" :size="16" />{{ trial.source }} · This account</p>
      <button
        class="btn quiet"
        data-testid="sc-save-login-reminder"
        type="button"
        :disabled="!!savingSettings"
        :aria-pressed="!!settings.careLoginReminder"
        @click="saveSettings({ careLoginReminder: !settings.careLoginReminder })"
      >
        {{
          settings.careLoginReminder
            ? 'Reminder saved without a name · Cancel'
            : 'Remind me here after restart without saving the app name'
        }}
      </button>
      <p v-if="!trial.reply">
        Only try this with a familiar app. Leave backup, sync and security tools on. Turn it off in login settings and try your
        usual work.
      </p>
      <p v-else role="status">
        {{
          trial.reply === 'missed'
            ? 'Turn it back on in the same settings. Open the app now if you need it.'
            : 'Check again after signing in next time. You can turn it back on there anytime.'
        }}
      </p>
      <div class="care-actions">
        <button
          v-if="destinations"
          type="button"
          class="btn"
          :disabled="opening || context.busy || loading"
          @click="manage(true)"
        >
          <AppIcon name="arrow" :size="16" />{{ trial.reply === 'missed' ? 'Reopen login settings' : 'Review login settings' }}
        </button>
        <button
          type="button"
          class="btn"
          :disabled="opening || context.busy || loading"
          data-testid="sc-recheck-login"
          @click="check()"
        >
          <AppIcon name="retry" :size="16" />Recheck entry
        </button>
        <button type="button" class="btn" :aria-pressed="trial.reply === 'missed'" @click="trial.reply = 'missed'">
          Yes, I missed it
        </button>
        <button type="button" class="btn" :aria-pressed="trial.reply === 'fine'" @click="trial.reply = 'fine'">
          No, it’s fine
        </button>
      </div>
      <p role="status" data-testid="sc-login-evidence">
        <AppIcon :name="trialState === 'uncertain' ? 'warning' : 'info'" :size="16" /> {{ trialNotes[trialState] }}
      </p>
      <span class="hint"
        >Since {{ new Date(trial.at).toLocaleTimeString() }} · App details stay in this tab. Confirm the switch in your login
        settings.</span
      >
    </div>
    <div v-if="task === 'data'" class="care-actions leftover-guide">
      <AppIcon name="history" :size="20" />
      <p class="grow">To review old cache files, select an app and verify its removal first.</p>
      <button type="button" class="btn" @click="task = 'app'"><AppIcon name="apps" :size="16" />Your apps</button>
      <button type="button" class="btn quiet" @click="emit('request', { type: 'navigate', section: 'cleanup' })">
        System Cleanup<AppIcon name="arrow" :size="16" />
      </button>
    </div>
    <template v-if="task === 'compare'">
      <AppComparison
        v-if="now && !loading"
        v-show="context.visible"
        :rows="findings"
        :disabled="opening || context.busy || !context.visible"
        :gaps="gaps"
        @inspect="inspect"
      />
    </template>
    <template v-else-if="now && (task !== 'watch' || changesReady)">
      <div v-if="task === 'all'" class="inventory-kinds" role="group" aria-label="Filter inventory by entry type">
        <button
          v-for="kind in totals"
          :key="kind.key"
          type="button"
          :aria-pressed="filter === kind.key"
          :data-kind="kind.key"
          @click="choose(kind.key)"
        >
          <span class="symbol"><AppIcon :name="kind.icon" :size="19" /></span>
          <span class="category">{{ kind.key === 'startup' ? 'Login entries seen' : kind.label }}</span>
          <strong>{{
            !kind.available || (kind.partial && !kind.count) ? '—' : (kind.partial ? '≥ ' : '') + kind.count.toLocaleString()
          }}</strong>
          <span class="track" aria-hidden="true"
            ><span :style="{ width: (current.length ? (kind.count / current.length) * 100 : 0) + '%' }"
          /></span>
        </button>
      </div>
      <section class="care-card apps-glass" aria-label="Local apps and startup entries">
        <div class="care-actions filters">
          <input
            v-model="query"
            class="input grow"
            aria-label="Find an app or source"
            type="search"
            placeholder="Search apps"
            autocomplete="off"
          />
          <select v-if="filter === 'app'" v-model="sort" class="select" aria-label="Sort apps">
            <option value="name">Name</option>
            <option value="size">Size</option>
            <option value="opened">Last opened</option>
          </select>
        </div>
        <div v-if="filter === 'app'" class="care-actions" role="group" aria-label="App groups">
          <button
            v-for="[key, label] in displayGroups"
            :key="key"
            class="app-chip"
            type="button"
            :aria-pressed="grouping === key"
            @click="grouping = key"
          >
            {{ label }}
          </button>
        </div>
        <div v-if="filter === 'startup' && loginGroups.length" class="care-actions" role="group" aria-label="Login status">
          <button type="button" class="app-chip" :aria-pressed="loginState === 'All'" @click="loginState = 'All'">All</button>
          <button
            v-for="group in loginGroups"
            :key="group.label"
            class="app-chip"
            type="button"
            :aria-pressed="loginState === group.label"
            @click="loginState = group.label"
          >
            {{ group.label }} · {{ group.count }}
          </button>
          <span class="hint">Check login settings for the full list.</span>
        </div>
        <div v-if="destinations" class="care-actions handoff" role="group" aria-label="Open on this computer">
          <span class="hint grow" role="status">{{ handoff }}</span>
          <button
            v-for="(label, key) in destinations"
            v-show="task === 'all' || (task === 'app' || task === 'data' ? key === 'apps' : key === 'startup')"
            :key="key"
            type="button"
            class="btn quiet"
            :aria-label="'Open ' + label"
            :data-testid="'sc-manage-' + key"
            :disabled="opening || loading || context.busy || !context.visible"
            @click="manage(key === 'startup')"
          >
            <AppIcon :name="key === 'startup' ? 'play' : 'apps'" :size="16" />{{ label }}<AppIcon name="arrow" :size="13" />
          </button>
        </div>
        <details>
          <summary>
            <AppIcon name="info" :size="16" /> Detailed · {{ new Date(now.observedAt).toLocaleTimeString() }}
            <span v-if="gaps"> · {{ plural(gaps, 'place') }} not fully checked</span>
          </summary>
          <p class="hint">
            Names come from app folders, launchers and registrations. Some locations, aliases or managed apps may be missing. One
            app can have multiple versions. Sizes are reported estimates or measured file totals excluding links.
          </p>
          <p v-if="task === 'startup'" class="hint">
            Registrations can be disabled or conditional. Check login settings for the full list and final switch.
          </p>
          <ul class="care-list">
            <li v-for="(source, index) in coverageSources" :key="index">
              <span class="grow">{{ source.label }} · {{ scope(source) }}</span>
              <span
                >{{ source.skipped && source.state === 'checked' ? 'Partly checked' : coverage[source.state] }} ·
                {{ source.entries.length }} listed <span v-if="source.skipped"> · {{ source.skipped }} skipped</span
                ><span v-if="source.excluded"> · {{ source.excluded }} excluded</span>
              </span>
            </li>
          </ul>
          <div class="care-actions filters">
            <select v-model="filter" class="select" aria-label="App evidence">
              <option v-if="task === 'all' || task === 'watch'" value="all">All current entries</option>
              <option v-if="task === 'all' || task === 'app'" value="app">Apps and launchers</option>
              <option v-if="task === 'all' || task === 'startup'" value="startup">Startup</option>
              <option v-if="task === 'all' || task === 'background'" value="background">Background</option>
              <option v-if="task === 'all' || task === 'app'" value="duplicates">Repeated app names</option>
              <option v-if="task === 'all' || task === 'data'" value="data">Possible leftovers</option>
              <option value="changes" :disabled="!before">Changes{{ before ? ' (' + changes + ')' : '' }}</option>
            </select>
            <select v-if="filter === 'app'" v-model="grouping" class="select" aria-label="App view">
              <option v-for="[id, label] in displayGroups" :key="id" :value="id">{{ label }}</option>
              <option value="login">Startup name matches</option>
              <option v-if="hasPublisher" value="publisher">By publisher</option>
            </select>
            <select v-model="area" class="select" aria-label="App scope">
              <option value="all">All scopes</option>
              <option value="account">This account</option>
              <option value="shared">Computer-wide</option>
            </select>
          </div>
          <div v-if="filter === 'app'" class="care-actions">
            <p class="hint grow" role="status">
              {{
                grouping === 'login'
                  ? 'Matching login names only. Check enabled items in system settings.'
                  : grouping === 'older'
                    ? 'Last recorded open only. Actual use may be more recent.'
                    : grouping === 'large'
                      ? 'Reported sizes are estimates. Apps without a size are left out.'
                      : grouping === 'publisher'
                        ? 'Reported publishers only. These names do not verify identity.'
                        : !hasPublisher && !hasSize && !hasDate
                          ? 'No publisher, size or opening dates reported for these entries.'
                          : 'Only reported details are shown.'
              }}
            </p>
            <button
              v-if="!sample"
              class="btn quiet"
              type="button"
              :disabled="loading || context.busy || measuring"
              @click="measure"
            >
              <AppIcon name="scan" :size="16" />{{ measuring ? 'Checking…' : 'Find running names' }}
            </button>
          </div>
          <p v-if="before" class="hint">
            <AppIcon name="compare" :size="16" /> {{ plural(changes, 'difference') }} since
            {{ new Date(before.observedAt).toLocaleTimeString() }}. A change in the list does not prove an install or uninstall.
          </p>
          <div v-if="sample && task !== 'data'" class="care-actions" role="group" aria-label="Process name matches">
            <button
              type="button"
              class="filter-chip"
              data-testid="sc-process-filter"
              :aria-pressed="onlyActivity"
              :disabled="!matched.length && !onlyActivity"
              @click="filterActivity(!onlyActivity)"
            >
              <AppIcon name="scan" :size="16" />{{
                plural(matched.length, 'entry with a matching process name', 'entries with matching process names')
              }}
            </button>
            <span class="hint"
              >{{ new Date(sample.observedAt).toLocaleTimeString() }} ·
              {{ sample.partial ? 'Partial sample' : 'Process sample' }}</span
            >
            <button type="button" class="btn quiet" @click="clearActivity">
              <AppIcon name="close" :size="16" />Clear activity
            </button>
          </div>
          <div v-if="before && delta.length" class="care-actions" role="group" aria-label="Compare changes">
            <button
              v-for="group in delta"
              :key="group.name"
              type="button"
              class="filter-chip"
              :aria-pressed="difference === group.name"
              @click="
                filter = 'changes';
                difference = difference === group.name ? undefined : group.name;
              "
            >
              <AppIcon
                :name="
                  group.name === 'Newly seen'
                    ? 'plus'
                    : group.name === 'No longer seen'
                      ? 'minus'
                      : group.name === 'Check coverage'
                        ? 'warning'
                        : 'compare'
                "
                :size="14"
              />
              {{ group.name }} · {{ group.count }}
            </button>
          </div>
        </details>
        <div v-if="filter === 'data' && before" class="care-actions">
          <button type="button" class="filter-chip" :aria-pressed="leftBehind" @click="leftBehind = !leftBehind">
            <AppIcon name="history" :size="15" />App entry no longer seen · {{ remaining.size }}
          </button>
          <span class="hint">An absent entry alone cannot confirm a leftover.</span>
        </div>
        <div v-if="onlyActivity || difference" class="care-actions">
          <button v-if="onlyActivity" type="button" class="app-chip" @click="filterActivity(false)">Clear activity filter</button>
          <button
            v-if="difference"
            type="button"
            class="app-chip"
            @click="
              filter = kinds.find((kind) => kind.key === task)?.key ?? 'all';
              difference = undefined;
            "
          >
            Clear changes filter
          </button>
        </div>
        <p v-if="task === 'all' && filter === 'data'" class="care-note">
          Name matches only. Ownership and safe removal are unverified.
        </p>
        <p v-if="filter === 'duplicates'" class="care-note">Several entries can point to one installation.</p>
        <p v-if="!results.length" role="status" class="hint">No matches in the checked sources.</p>
        <p v-else-if="grouping === 'older'" class="hint">
          Last recorded opening at least 90 days ago. Missing dates are excluded.
        </p>
        <p v-else-if="grouping === 'large'" class="hint">At least 100 MiB. Missing sizes are excluded.</p>
        <div v-if="active" class="review">
          <div ref="list" class="choices scroll" role="group" aria-label="Inventory results" @scroll.passive="moreRows">
            <button v-for="row in page" :key="row.id" type="button" :aria-pressed="active === row" @click="selected = row.id">
              <span class="choice-symbol">
                <NativeAppIcon
                  v-if="row.current && row.source.kind === 'app'"
                  :token="row.entry.token"
                  :name="row.entry.name"
                  :size="48"
                />
                <NativeAppIcon
                  v-else-if="row.current && row.entry.owner && ownerIcons.get(row.entry.owner)"
                  :token="ownerIcons.get(row.entry.owner) ?? ''"
                  :name="row.entry.owner"
                  :size="48"
                />
                <AppIcon v-else :name="kinds.find((kind) => kind.key === row.source.kind)?.icon ?? 'apps'" :size="28" />
              </span>
              <strong
                ><bdi>{{ row.name }}</bdi></strong
              >
              <span>{{ row.change || row.entry.owner || row.entry.origin || row.source.label }}</span>
              <span v-if="row.source.kind === 'app'" class="num">{{ sizeLabel(row) }}</span>
              <span v-else-if="row.source.kind === 'startup'" class="num">{{ stateLabel(row) }}</span>
              <span v-if="observed(row, sample).length" class="matched">Process name match</span>
            </button>
          </div>
          <article class="preview">
            <div class="care-actions">
              <NativeAppIcon
                v-if="active.current && active.source.kind === 'app'"
                :token="active.entry.token"
                :name="active.entry.name"
                :size="52"
              />
              <NativeAppIcon
                v-else-if="active.current && active.entry.owner && ownerIcons.get(active.entry.owner)"
                :token="ownerIcons.get(active.entry.owner) ?? ''"
                :name="active.entry.owner"
                :size="52"
              />
              <h3 ref="detail" class="grow" tabindex="-1">
                <bdi>{{ active.name }}</bdi>
              </h3>
              <span class="badge">{{ evidence[active.source.kind] }}</span>
            </div>
            <p>{{ active.source.label }} · {{ scope(active.source) }}</p>
            <p v-if="active.source.kind === 'startup'" class="hint">
              {{ stateLabel(active) }} · {{ active.entry.owner || 'Owner not recorded' }}
              <span v-if="active.entry.origin"> · {{ active.entry.origin }}</span>
            </p>
            <details v-if="versions.length > 1">
              <summary>{{ plural(versions.length, 'entry', 'entries') }} for this app</summary>
              <ul class="care-list">
                <li v-for="row in versions" :key="row.id">
                  <span class="grow"
                    >{{ row.source.label }} · {{ scope(row.source) }} · {{ row.entry.version || 'Version unknown' }}</span
                  >
                  <span>{{ sizeLabel(row) }}</span>
                </li>
              </ul>
            </details>
            <div v-if="detailApp" class="care-actions" role="group" aria-label="App details">
              <button
                type="button"
                v-for="tab in pages.filter(
                  (page) => page.id !== 'overview' && (page.id !== 'remove' || (task !== 'watch' && reviewable)),
                )"
                :key="tab.id"
                class="btn quiet"
                :data-testid="'sc-app-page-' + tab.id"
                :aria-expanded="areaTab === tab.id"
                @click="areaTab = areaTab === tab.id ? 'overview' : tab.id"
              >
                <AppIcon :name="tab.icon" :size="15" />{{ tab.label }}
              </button>
            </div>
            <div v-if="detailApp && areaTab === 'overview'" class="app-facts">
              <span v-if="active.entry.publisher"
                ><AppIcon name="tag" :size="15" /> <bdi>{{ active.entry.publisher }}</bdi></span
              >
              <span><AppIcon name="folder" :size="15" /> {{ sizeLabel(active) }}</span>
              <span
                ><AppIcon name="history" :size="15" /> Last opened ·
                {{ active.entry.lastOpened ? new Date(active.entry.lastOpened).toLocaleDateString() : 'Not recorded' }}</span
              >
              <span v-if="active.entry.origin">{{ active.entry.origin }}</span>
              <span v-if="active.entry.architecture">{{ active.entry.architecture }}</span>
              <span v-if="builtIn(active.entry, active.source)">Built in · Protected</span>
              <span v-else-if="active.entry.viewOnly">Managed by its owner</span>
              <span v-if="ownedLogin.length"
                ><AppIcon name="play" :size="15" />{{ plural(ownedLogin.length, 'included login item') }}</span
              >
              <span v-else-if="login.has(active.id)"><AppIcon name="play" :size="15" />Possible startup entry</span>
              <span v-else><AppIcon name="play" :size="15" />Login status unknown</span>
            </div>
            <ul v-if="areaTab === 'startup' && ownedLogin.length" aria-label="Included login items" class="care-list">
              <li v-for="row in ownedLogin" :key="row.id">
                <bdi class="grow">{{ row.name }}</bdi><span>{{ stateLabel(row) }}</span>
              </li>
            </ul>
            <p v-if="detailApp && areaTab === 'remove'" class="care-note">
              {{
                reviewable
                  ? 'Review one app at a time. Back up your work and keep a way to reinstall.'
                  : active.repeated
                    ? 'Several app entries share this name. Check each copy with the app manager.'
                    : 'This app is protected. Check your system settings.'
              }}
            </p>
            <button
              type="button"
              class="btn"
              v-if="
                detailApp &&
                active.entry.revealToken &&
                task !== 'watch' &&
                (areaTab === 'files' || (areaTab === 'overview' && !reviewable))
              "
              :disabled="loading || opening || context.busy || !context.visible"
              data-testid="sc-app-reveal"
              @click="showApp(active.entry.revealToken)"
            >
              <AppIcon name="folder" :size="16" />{{
                context.snapshot?.platform === 'macos' ? 'Show in Finder' : 'Show app folder'
              }}
            </button>
            <RemovalReview
              v-if="!loading && task !== 'watch' && reviewable"
              v-show="areaTab === 'overview' || areaTab === 'remove'"
              :key="active.entry.token + now.observedAt"
              :token="active.entry.token"
              :reveal-token="active.entry.revealToken"
              :name="active.name"
              :context="context"
              @request="emit('request', $event)"
            />
            <p v-if="active.change" class="care-note">
              {{ active.change
              }}<span v-if="active.change === 'Check coverage'"
                >. One reading was incomplete. A change could not be verified.</span
              >
            </p>
            <p v-if="areaTab === 'overview' && (active.entry.version || active.source.kind === 'app')" class="hint">
              {{ active.entry.version ? 'Version ' + active.entry.version : 'Version unknown' }}
              <span v-if="active.previous?.version"> · Earlier version {{ active.previous.version }}</span>
            </p>
            <details v-if="areaTab === 'overview' && active.entry.modified !== null">
              <summary>Entry details</summary>
              <p class="hint">
                Entry modified {{ new Date(active.entry.modified).toLocaleString() }}.
                <span v-if="!active.entry.lastOpened">Last use is unknown.</span>
              </p>
            </details>
            <button
              type="button"
              class="btn"
              v-if="destinations && areaTab === 'startup'"
              :disabled="opening || context.busy || loading"
              @click="manage(true)"
            >
              <AppIcon name="arrow" :size="16" />Open {{ destinations.startup }}
            </button>
            <button
              type="button"
              class="btn"
              v-if="task === 'startup' && canTryLogin(active) && !trial"
              :disabled="opening || context.busy || loading"
              data-testid="sc-try-login"
              @click="tryLogin"
            >
              Try without it
            </button>
            <AppInsight
              :key="'insight-' + active.id"
              :row="active"
              :area="areaTab"
              :rows="findings"
              :platform="context.snapshot?.platform"
              :sample="sample"
              :pending="measuring"
              :disabled="loading || context.busy || !context.visible"
              :failed="activityError"
              @measure="measure"
              @inspect="inspect"
            />
            <details :key="'advice-' + active.id">
              <summary><AppIcon name="info" :size="16" /> What to check</summary>
              <p class="hint">{{ nextStep(active, context.snapshot?.platform) }}</p>
            </details>
            <details v-if="active.current" :key="active.id">
              <summary>
                <AppIcon name="shield" :size="16" />
                {{ active.source.kind === 'app' ? 'Preview removal risks' : 'Before making a change' }}
              </summary>
              <p v-if="active.source.kind === 'app'">
                Back up your work and keep the installer or licence handy. Removal can affect shared tools, other accounts and the
                apps that open your files.
              </p>
              <p v-else-if="active.source.kind === 'startup'">
                Note your settings first. Changes can take effect the next time you sign in. Restoring a session can reopen an
                app.
              </p>
              <p v-else>
                Keep shared components and data in place. Check backups, other accounts and pending work with the app owner.
              </p>
              <p class="hint">QuireHut cannot undo changes made in another app. Recheck here to compare the visible entries.</p>
            </details>
          </article>
        </div>
      </section>
    </template>
  </template>
</template>

<style scoped>
.answer {
  font: 500 21px/1.2 var(--display);
  color: var(--ink);
}
.apps-glass {
  background: color-mix(in srgb, var(--panel) 91%, transparent);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
}
.app-chip {
  font-size: 13px;
  border-radius: 20px;
  padding: 8px 13px;
  background: var(--sunken);
  color: var(--ink);
}
.app-chip:hover,
.app-chip[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
  box-shadow: inset 0 0 0 1px var(--action);
}
.choices .num {
  color: var(--muted);
}
.choice-symbol {
  min-width: 48px;
  min-height: 48px;
}

.filters .input {
  flex: 2 1 190px;
}
.filters .select {
  flex: 1 1 165px;
  width: auto;
}
:root[data-theme='contrast'] .choices [aria-pressed='true'] {
  box-shadow: inset 4px 0 var(--action);
}
:root[data-theme='contrast'] .preview {
  border: 1px solid var(--ink);
}
.app-facts span {
  display: flex;
  align-items: center;
  font-size: 13px;
  gap: 5px;
  padding: 7px;
  border-radius: var(--r);
}
.app-facts {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}
.app-facts:empty {
  display: none;
}
.app-facts span {
  background: var(--panel);
  overflow-wrap: anywhere;
  min-width: 0;
}
.app-facts span svg {
  flex: none;
  color: var(--action);
}
.leftover-guide {
  padding: 12px 16px;
  color: var(--tint-ink);
  background: var(--tint);
  border-radius: var(--r-l);
}
.handoff .btn {
  font-size: 13px;
  font-weight: 500;
  color: var(--action);
  background: color-mix(in srgb, var(--qh-mint) 9%, var(--panel));
}
.handoff .btn:hover:enabled {
  background: var(--tint);
}

.inventory-kinds {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 12px;
}
.inventory-kinds button {
  --accent: var(--action);
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  align-items: center;
  text-align: left;
  gap: 2px 10px;
  padding: 14px;
  border: 1px solid var(--line);
  background: var(--panel);
  border-radius: var(--r-l);
  box-shadow: var(--shadow-1);
}
.inventory-kinds button:hover,
.inventory-kinds button[aria-pressed='true'] {
  border-color: var(--accent);
  background: color-mix(in srgb, var(--accent) 6%, var(--panel));
}
.inventory-kinds [data-kind='startup'] {
  --accent: color-mix(in srgb, var(--action) 75%, var(--qh-mint));
}
.inventory-kinds [data-kind='background'] {
  --accent: var(--tint-ink);
}
.inventory-kinds [data-kind='data'] {
  --accent: var(--warn);
}
.symbol {
  display: grid;
  place-items: center;
  width: 36px;
  height: 36px;
  grid-row: 1 / 3;
  color: var(--accent);
  border-radius: var(--r);
  background: color-mix(in srgb, var(--accent) 10%, var(--panel));
}
.category {
  color: var(--muted);
  font-size: 12px;
}
.inventory-kinds strong {
  font: 500 22px/1.1 var(--display);
  font-variant-numeric: tabular-nums;
}
.track {
  grid-column: 1 / -1;
  height: 4px;
  background: var(--sunken);
  margin-top: 10px;
  border-radius: 4px;
  overflow: hidden;
}
.track span {
  display: block;
  height: 100%;
  background: var(--accent);
}
.filter-chip {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 13px;
  padding: 6px 9px;
  border-radius: var(--r);
  background: var(--sunken);
}
.filter-chip:hover,
.filter-chip[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
}
.filter-chip[aria-pressed='true'] {
  box-shadow: inset 0 0 0 1px var(--action);
}
.matched {
  color: var(--action);
}
.choice-symbol {
  display: grid;
  place-items: center;
  grid-row: 1 / 5;
  align-self: center;
  color: var(--action);
}
summary svg,
.hint svg {
  vertical-align: middle;
}
summary,
.review strong,
.review .badge {
  font-weight: 500;
}
.review h3 {
  min-width: 0;
  font: 500 19px/1.26 var(--display);
}
.inventory-kinds [data-kind='data'] .track span {
  background: var(--qh-amber);
}
.inventory-kinds [data-kind='background'] .track span {
  background: var(--qh-mint);
}
@container (max-width:800px) {
  .inventory-kinds {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
}

summary {
  color: var(--action);
  cursor: pointer;
}
details[open] summary,
details p {
  margin-bottom: 6px;
}
.review {
  display: grid;
  grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
  gap: 16px;
}
.choices {
  max-height: clamp(324px, 53vh, 730px);
  overscroll-behavior: contain;
  overflow: auto;
}
.choices button {
  width: 100%;
  display: grid;
  grid-template-columns: 48px minmax(0, 1fr);
  gap: 3px 10px;
  padding: 11px 9px;
  text-align: left;
  border-radius: var(--r);
  overflow-wrap: anywhere;
}
.choices button:hover,
.choices [aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.choices button > :not(.choice-symbol) {
  grid-column: 2;
}
.choices span {
  font-size: 12px;
}
.preview {
  display: grid;
  padding: 16px;
  border-radius: var(--r);
  background: color-mix(in srgb, var(--sunken) 65%, var(--panel));
  min-width: 0;
  align-content: start;
  gap: 8px;
}
.input,
.select {
  min-width: 0;
  max-width: 100%;
}
@container (max-width:680px) {
  .review {
    grid-template-columns: minmax(0, 1fr);
  }
  .choices {
    max-height: 240px;
  }
}
</style>
