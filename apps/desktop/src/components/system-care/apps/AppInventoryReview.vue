<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { CareActivity } from '@/bindings/CareActivity';
import { appView, remainingData, type AppView } from '@/lib/system-care/apps/profile';
import { differences, loginMatches, matchingProcesses, observed, type Difference } from '@/lib/system-care/apps/insights';
import NativeAppIcon from '@/components/system-care/NativeAppIcon.vue';
import AppComparison from './AppComparison.vue';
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
const pageSize = 12;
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
const leftBehind = ref(false);
const remaining = computed(() => remainingData(findings.value));
const login = computed(() => loginMatches(findings.value));
const hasPublisher = computed(() => focused.value.some((row) => row.current && !!row.entry.publisher));
const hasSize = computed(() => focused.value.some((row) => row.current && !!row.entry.sizeBytes));
const hasDate = computed(() => focused.value.some((row) => row.current && !!row.entry.lastOpened));
const difference = ref<Difference>();
const changeRows = computed(() => matchingEntries(focused.value, query.value, 'changes', area.value));
const delta = computed(() => differences(changeRows.value));
const filtered = computed(() => {
  if (filter.value !== 'changes') {
    const rows = matchingEntries(focused.value, query.value, filter.value, area.value);
    if (filter.value === 'app') return appView(rows, grouping.value, now.value?.observedAt ?? 0, login.value);
    if (filter.value === 'startup') return startupFirst(rows);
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
const page = computed(() => results.value.slice(offset.value, offset.value + pageSize));
const active = computed(() => page.value.find((row) => row.id === selected.value) ?? page.value[0]);
const detail = ref<HTMLElement>();
const detailApp = computed(() => active.value?.current && active.value.source.kind === 'app');
const reviewable = computed(() => {
  const row = active.value;
  return !!(
    row &&
    detailApp.value &&
    row.entry.name &&
    !row.repeated &&
    !/quirehut|foliofern/i.test(row.entry.name) &&
    !['System applications', 'Utilities'].includes(row.source.label)
  );
});
watch(active, () => (areaTab.value = 'overview'), { flush: 'sync' });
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
const gaps = computed(() => now.value?.sources.filter((s) => s.state !== 'checked' || s.skipped).length ?? 0);
const changes = computed(() => focused.value.filter((r) => r.change).length);

const kinds = [
  {
    key: 'app',
    icon: 'apps',
    label: 'Apps & launchers',
    title: 'Uninstall apps',
    hint: 'Choose an app to see how to remove it.',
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
    count: current.value.filter((row) => row.source.kind === kind.key).length,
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
  },
  { flush: 'sync' },
);
watch(
  [query, filter, area, now, difference, grouping, leftBehind],
  () => {
    offset.value = 0;
    selected.value = undefined;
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
  <template v-else-if="task && (context.visible || task === 'compare')">
    <div class="care-actions">
      <span class="hint grow" role="status">
        <template v-if="loading">Checking apps and startup entries…</template>
        <template v-else-if="task === 'watch'">Compare the same locations before and after setup.</template>
        <template v-else-if="task === 'startup'">Check which items are enabled in your login settings.</template>
        <template v-else-if="task === 'background'"
          >These helpers can run in the background. Their current activity is unknown.</template
        >
        <template v-else-if="task === 'data'">A matching name alone cannot tell you whether files are safe to remove.</template>
        <template v-else-if="task === 'compare'">Compare apps without making changes.</template>
        <template v-else-if="task === 'app'">Select an app to see its uninstall options. Some entries are shortcuts.</template>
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
      <button v-if="now" type="button" class="btn quiet" @click="clear()"><AppIcon name="close" :size="16" />Clear review</button>
    </div>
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
    <div v-if="trial && task === 'startup'" class="care-note" data-testid="sc-login-trial">
      <div class="care-actions">
        <h3 class="grow">
          Did you miss <bdi>{{ trial.name }}</bdi>?
        </h3>
        <button type="button" class="btn quiet" @click="trial = undefined">Dismiss</button>
      </div>
      <p class="hint"><AppIcon name="play" :size="16" />{{ trial.source }} · This account</p>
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
        >Since {{ new Date(trial.at).toLocaleTimeString() }} · This tab only. Confirm the switch in your login settings.</span
      >
    </div>
    <div v-if="task === 'data'" class="care-actions leftover-guide">
      <AppIcon name="history" :size="20" />
      <p class="grow">To review old cache files, select an app and verify its removal first.</p>
      <button type="button" class="btn" @click="task = 'app'"><AppIcon name="apps" :size="16" />Uninstall apps</button>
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
          <span class="category">{{ kind.label }}</span>
          <strong>{{ kind.available ? kind.count.toLocaleString() : '—' }}</strong>
          <span class="track" aria-hidden="true"
            ><span :style="{ width: (current.length ? (kind.count / current.length) * 100 : 0) + '%' }"
          /></span>
        </button>
      </div>
      <section class="care-card" aria-label="Local apps and startup entries">
        <div v-if="destinations" class="care-actions handoff" role="group" aria-label="Open on this computer">
          <span class="hint grow" role="status">{{ handoff || 'Open on this computer' }}</span>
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
            <AppIcon :name="gaps ? 'warning' : 'check'" :size="16" /> {{ new Date(now.observedAt).toLocaleTimeString() }} ·
            {{ gaps ? plural(gaps, 'source') + ' with gaps' : 'Review coverage' }}
          </summary>
          <p class="hint">
            These readings stay here until you replace them, clear this review or close the tab. Only top-level entries in
            standard locations are checked. Other locations, shortcuts to other apps and managed settings can be missed. Links,
            unavailable items and unreadable labels are skipped. Data folder counts include hidden names.
          </p>
          <ul class="care-list">
            <li v-for="(source, index) in now.sources" :key="index">
              <span class="grow">{{ source.label }} · {{ scope(source) }}</span>
              <span
                >{{ coverage[source.state] }} · {{ source.entries.length }} listed<span v-if="source.skipped">
                  · {{ source.skipped }} skipped</span
                ></span
              >
            </li>
          </ul>
        </details>
        <div class="care-actions filters">
          <input
            v-model="query"
            class="input grow"
            aria-label="Find an app or source"
            type="search"
            placeholder="Name, source or publisher"
            autocomplete="off"
          />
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
            <option value="all">All listed apps</option>
            <option value="login">Startup name matches</option>
            <option v-if="hasSize" value="large">Large · 100 MiB or more</option>
            <option v-if="hasPublisher" value="publisher">By publisher</option>
            <option v-if="hasDate" value="older">Last open · 90+ days ago</option>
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
        <div v-if="filter === 'data' && before" class="care-actions">
          <button type="button" class="filter-chip" :aria-pressed="leftBehind" @click="leftBehind = !leftBehind">
            <AppIcon name="history" :size="15" />App entry no longer seen · {{ remaining.size }}
          </button>
          <span class="hint">An absent entry alone cannot confirm a leftover.</span>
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
        <p v-if="task === 'all' && filter === 'data'" class="care-note">
          Name matches only. Ownership and safe removal are unverified.
        </p>
        <p v-if="filter === 'duplicates'" class="care-note">Several entries can point to one installation.</p>
        <div class="care-actions">
          <span class="hint grow" role="status">{{
            results.length
              ? offset + 1 + '–' + (offset + page.length) + ' of ' + results.length
              : 'No matches in the checked sources.'
          }}</span>
          <template v-if="results.length > pageSize">
            <button
              type="button"
              class="icon-btn"
              aria-label="Previous results"
              title="Previous results"
              :disabled="offset === 0"
              @click="offset -= pageSize"
            >
              <AppIcon name="left" :size="18" />
            </button>
            <button
              type="button"
              class="icon-btn"
              aria-label="Next results"
              title="Next results"
              :disabled="offset + pageSize >= results.length"
              @click="offset += pageSize"
            >
              <AppIcon name="chevron" :size="18" />
            </button>
          </template>
        </div>
        <div v-if="active" class="review">
          <div ref="list" class="choices scroll" role="group" aria-label="Inventory results">
            <button v-for="row in page" :key="row.id" type="button" :aria-pressed="active === row" @click="selected = row.id">
              <span class="choice-symbol">
                <NativeAppIcon v-if="row.current && row.source.kind === 'app'" :token="row.entry.token" :name="row.entry.name" />
                <AppIcon v-else :name="kinds.find((kind) => kind.key === row.source.kind)?.icon ?? 'apps'" :size="19" />
              </span>
              <strong
                ><bdi>{{ row.name }}</bdi
                >{{ row.entry.version ? ' · ' + row.entry.version : '' }}</strong
              >
              <span>{{ row.source.label }} · {{ scope(row.source) }}</span>
              <span v-if="row.entry.publisher || row.entry.sizeBytes">
                <bdi v-if="row.entry.publisher">{{ row.entry.publisher }}</bdi>{{
                  row.entry.publisher && row.entry.sizeBytes ? ' · ' : ''
                }}{{ row.entry.sizeBytes ? bytes(row.entry.sizeBytes) : '' }}
              </span>
              <span v-if="grouping === 'older' && row.entry.lastOpened"
                >Opened {{ new Date(row.entry.lastOpened).toLocaleDateString() }}</span
              >
              <span v-if="login.has(row.id)" class="matched">Startup name match</span>
              <span v-if="row.change">{{ row.change }}</span>
              <span v-if="observed(row, sample).length" class="matched">Process name match</span>
            </button>
          </div>
          <article class="preview">
            <div class="care-actions">
              <NativeAppIcon
                v-if="active.current && active.source.kind === 'app'"
                :token="active.entry.token"
                :name="active.entry.name"
                :size="42"
              />
              <h3 ref="detail" class="grow" tabindex="-1">
                <bdi>{{ active.name }}</bdi>
              </h3>
              <span class="badge">{{ evidence[active.source.kind] }}</span>
            </div>
            <p>{{ active.source.label }} · {{ scope(active.source) }}</p>
            <div v-if="detailApp" class="app-areas" role="group" aria-label="App details">
              <button
                type="button"
                v-for="tab in pages.filter((page) => page.id !== 'remove' || task !== 'watch')"
                :key="tab.id"
                :data-testid="'sc-app-page-' + tab.id"
                :aria-pressed="areaTab === tab.id"
                @click="areaTab = tab.id"
              >
                <AppIcon :name="tab.icon" :size="15" />{{ tab.label }}
              </button>
            </div>
            <div v-if="detailApp && areaTab === 'overview'" class="app-facts">
              <span v-if="active.entry.publisher"
                ><AppIcon name="tag" :size="15" /> <bdi>{{ active.entry.publisher }}</bdi></span
              >
              <span v-if="active.entry.sizeBytes"
                ><AppIcon name="folder" :size="15" /> {{ bytes(active.entry.sizeBytes) }} reported</span
              >
              <span v-if="active.entry.lastOpened"
                ><AppIcon name="history" :size="15" /> Last recorded open
                {{ new Date(active.entry.lastOpened).toLocaleDateString() }}</span
              >
              <span v-if="login.has(active.id)"><AppIcon name="play" :size="15" />Possible startup entry</span>
            </div>
            <p v-if="detailApp && areaTab === 'remove'" class="care-note">
              {{
                reviewable
                  ? 'Review one app at a time. Back up your work and keep a way to reinstall.'
                  : active.repeated
                    ? 'Several app entries share this name. Check each copy with the app manager.'
                    : 'This app is protected. Check your system settings.'
              }}
            </p>
            <RemovalReview
              v-if="!loading && task !== 'watch' && reviewable"
              v-show="areaTab === 'overview' || areaTab === 'remove'"
              :key="active.entry.token + now.observedAt"
              :token="active.entry.token"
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
            <p v-if="areaTab === 'overview' && active.entry.modified !== null" class="hint">
              Entry modified {{ new Date(active.entry.modified).toLocaleString() }}.
              <span v-if="!active.entry.lastOpened">Last use is unknown.</span>
            </p>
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
.app-areas {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  padding: 4px;
  border-radius: var(--r);
  background: var(--panel);
}
.app-areas button,
.app-facts span {
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 13px;
  gap: 5px;
  padding: 7px;
  border-radius: var(--r);
}
.app-areas button {
  flex: 1 0 auto;
}
.app-areas button:hover,
.app-areas button[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.app-areas button[aria-pressed='true'] {
  box-shadow: inset 0 0 0 1px var(--action);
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
  max-height: 330px;
  overflow: auto;
}
.choices button {
  width: 100%;
  display: grid;
  grid-template-columns: 32px minmax(0, 1fr);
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
    max-height: 160px;
  }
}
</style>
