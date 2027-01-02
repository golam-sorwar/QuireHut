<script setup lang="ts">
import { computed, defineAsyncComponent, provide, nextTick, ref, watch, type Component } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import CareIcon from '@/components/system-care/CareIcon.vue';
import { useSpeedWindow } from '@/lib/system-care/performance/window';
import CareCheck from '@/components/system-care/CareCheck.vue';
import RoomScene from '@/components/system-care/RoomScene.vue';
import CarePreferences from '@/components/system-care/CarePreferences.vue';
import SystemDetails from '@/components/system-care/SystemDetails.vue';
import WorkspaceSize from '@/components/WorkspaceSize.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { settings, working, tabs, isRunning, hasUnsaved } from '@/lib/store';
import { call } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import { useVisible } from '@/lib/shortcuts';
import { isSection, sections, type Section, type SystemCareContext, type SystemCareRequest } from '@/lib/system-care/contract';
import { useCareRun } from '@/lib/system-care/careRun';
import { initialAccess, reviewAccess, useCareReview } from '@/lib/system-care/review';
import type { Scope } from '@/lib/system-care/privacy/permissions';
import { shareCarePlan } from '@/lib/system-care/sharedPlan';
import { rooms, rail, scene, hero, askCare, type Room } from '@/lib/system-care/scenes';
import { background } from '@/lib/system-care/maintenance/background';
const RecoveryPanel = defineAsyncComponent(() => import('@/components/system-care/cleanup/CacheReview.vue'));
function closeSafety() {
  select('safety', true);
  void receipts();
}
const panels: Record<Section, Component> = {
  cleanup: defineAsyncComponent(() => import('@/components/system-care/cleanup/CleanupPanel.vue')),
  storage: defineAsyncComponent(() => import('@/components/system-care/storage/StoragePanel.vue')),
  apps: defineAsyncComponent(() => import('@/components/system-care/apps/AppsPanel.vue')),
  performance: defineAsyncComponent(() => import('@/components/system-care/performance/PerformancePanel.vue')),
  privacy: defineAsyncComponent(() => import('@/components/system-care/privacy/PrivacyPanel.vue')),
  maintenance: defineAsyncComponent(() => import('@/components/system-care/maintenance/MaintenancePanel.vue')),
};
const props = defineProps<{ id: string; section?: string; routeSerial?: number }>();
const visible = useVisible();
const occupied = computed(
  () => !!working.value || tabs.some((t) => t.kind === 'tool' && t.tool === 'capture' && (isRunning(t) || hasUnsaved(t))),
);
const previous = ref(settings.keepCareTotals ? settings.careTotals[0] : undefined);
const outdated = ref(false);
const loadedOnce = ref(false);
const { recursive, busy, pending, revision, folder, snapshot, error, refresh, chooseFolder, cancel, drive, mapDrive, stopMap } =
  useCareReview(props.id, visible);
const expanded = ref(false);
const shell = ref<HTMLElement>();
const active = ref<Room>(isSection(props.section) ? props.section : 'overview');
const visited = ref(new Set<Section>());
const accessRevision = ref(0);
watch(
  [() => settings.careFolderChoice, () => settings.careProtectedChoice],
  (next, previous) => {
    if (previous.some((value, i) => value === true && next[i] !== true)) accessRevision.value++;
  },
  { flush: 'sync' },
);
const detail = ref(false);
const task = ref<string>();
type InventoryRequest = Extract<SystemCareRequest, { type: 'inventory' }>;
const inventory = ref<InventoryRequest>();
const prefs = ref<'history' | 'ignore'>();
const asking = ref(false);
const query = ref('');
const answer = computed(() => askCare(query.value));
const recents = ref<number | null>(null);
const platform = computed(
  () =>
    (({ macos: 'macOS', windows: 'Windows', linux: 'Linux' }) as Record<string, string>)[snapshot.value?.platform ?? ''] ??
    'This computer',
);
const section = computed<Section>(() => (isSection(active.value) ? active.value : 'cleanup'));
const panelShown = computed(() => active.value === 'storage' || (active.value !== 'overview' && detail.value));
const context = computed<SystemCareContext>(() => ({
  tabId: props.id,
  visible: visible.value,
  revision: revision.value,
  busy: busy.value,
  folder: folder.value,
  recursive: recursive.value,
  snapshot: snapshot.value,
  error: error.value,
  drive: drive.value,
}));
const run = useCareRun(
  () => context.value,
  (e) => {
    if (e.type !== 'refresh') return;
    // A hidden tab reads nothing. It catches up when it is shown.
    if (visible.value) void refresh();
    else outdated.value = true;
  },
);
const { stage, data, held, amount, checked, pending: changing } = run;
useSpeedWindow(
  computed(() => active.value === 'performance' && visible.value && !occupied.value && stage.value === 'results'),
  (performance) => {
    data.value = { ...data.value, performance };
  },
);
const plan = shareCarePlan(run, showReview);
const { detailed } = plan;
const cacheBytes = computed(() =>
  plan.groups.value.filter((g) => g.kind === 'cleanup' || g.kind === 'privacy').reduce((n, g) => n + g.bytes, 0),
);
const info = computed(() => {
  const value = hero(active.value, data.value, cacheBytes.value, held.value, recents.value);
  if (active.value === 'apps' && run.newLogins.value) {
    const count = run.newLogins.value;
    value.title = count === 1 ? 'One new login item' : count + ' new login items';
    value.subtitle = 'Added since the previous check in this tab.';
    value.cta = 'Review login items';
    value.task = 'startup';
  }
  return value;
});
const locked = computed(() => changing.value || stage.value === 'moving');
const stamp = computed(() => {
  const t = checked.value || snapshot.value?.observedAt;
  return t ? new Date(t).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' }) : '';
});
function reviewDrive() {
  if (!snapshot.value?.activeCount && !folder.value) void mapDrive();
}
function recheck() {
  if (locked.value || occupied.value || busy.value) return;
  const again = !run.keys.value.length && stage.value === 'results';
  if (!again && !folder.value) void mapDrive();
  const reading = refresh();
  const current = revision.value;
  void reading.then(() => {
    if (current !== revision.value) return;
    if (again && visible.value && !busy.value && stage.value === 'results' && !run.keys.value.length && !occupied.value)
      void run.start(section.value);
  });
}
watch(stage, (next) => {
  if (next === 'checking' && !run.retrying.value) reviewDrive();
  if (next !== 'checking') previous.value = undefined;
  if (next === 'stopped') stopMap();
  if (next === 'finished') void receipts();
});
async function receipts() {
  try {
    const r = await call('careRecovery');
    if (stage.value !== 'checking') data.value = { ...data.value, recovery: r };
  } catch {
    if (stage.value !== 'checking') data.value = { ...data.value, recovery: null };
  }
}
watch(occupied, run.hold, { immediate: true });
watch(
  [visible, busy, active, occupied],
  ([shown, working, room, occupiedNow]) => {
    if (!shown || working || locked.value || occupiedNow) return;
    if (!loadedOnce.value) {
      loadedOnce.value = true;
      if (previous.value && room === 'overview' && stage.value === 'welcome') void run.start();
    }
    if (room === 'privacy')
      void call('careHistory', { action: 'preview' }).then(
        (r) => (recents.value = r?.count ?? null),
        () => (recents.value = null),
      );
    if (room === 'safety') {
      void receipts();
      return;
    }
    if (room === 'storage' && !drive.value) reviewDrive();
    if (room !== 'overview' && stage.value === 'welcome' && task.value !== 'permissions') void run.start(section.value);
  },
  { immediate: true },
);
watch(visible, (shown) => {
  if (!shown || !outdated.value) return;
  outdated.value = false;
  void refresh();
});
let permission: Scope = 'folders';
function select(room: Room, focus = false, action?: string, handoff?: InventoryRequest) {
  if (locked.value) return;
  permission = 'folders';
  active.value = room;
  detail.value = !!action;
  task.value = action;
  inventory.value = handoff;
  if (panelShown.value) visited.value.add(section.value);
  void nextTick(() => {
    const el = shell.value?.querySelector<HTMLElement>('[role=tabpanel]:not([style*="display: none"])');
    if (el) el.scrollTop = 0;
    if (focus) shell.value?.querySelector<HTMLElement>('[role=tab][aria-selected=true]')?.focus();
  });
}
provide(initialAccess, () => permission);
provide(reviewAccess, (scope) => {
  if (locked.value) return;
  if (scope === 'folders' && snapshot.value?.platform !== 'macos') {
    prefs.value = 'ignore';
    return;
  }
  select('privacy', true, 'permissions');
  permission = scope ?? 'folders';
});
function showReview() {
  if (!['results', 'review'].includes(stage.value)) return;
  select('overview');
  stage.value = 'review';
}
function open(action: string) {
  if (action === 'start') {
    void run.start();
    return;
  }
  if (action === 'ignore' || action === 'history') {
    prefs.value = action;
    return;
  }
  if (action === 'review') {
    if (stage.value === 'results' || stage.value === 'review') plan.review();
    else select('cleanup', false, 'caches');
    return;
  }
  select(active.value, false, action);
}
function ask() {
  const route = answer.value;
  if (!route) return;
  asking.value = false;
  query.value = '';
  select(route[0], true);
  if (route[1]) open(route[1]);
}
watch(
  () => [props.section, props.routeSerial],
  () => {
    if (isSection(props.section)) select(props.section, true);
    else if (props.section === 'overview') select('overview', true);
    else if (props.section === 'monitor') select('maintenance', true, 'monitor');
  },
);
if (props.section === 'monitor') select('maintenance', false, 'monitor');
function move(event: KeyboardEvent) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
  const i = rail.indexOf(active.value);
  const keys: Record<string, number> = {
    ArrowLeft: i - 1,
    ArrowRight: i + 1,
    ArrowUp: i - 1,
    ArrowDown: i + 1,
    Home: 0,
    End: rail.length - 1,
  };
  const index = keys[event.key];
  if (index === undefined) return;
  event.preventDefault();
  select(rail[(index + rail.length) % rail.length]!, true);
}
function restore(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || !expanded.value) return;
  event.preventDefault();
  expanded.value = false;
  void nextTick(() => shell.value?.querySelector<HTMLButtonElement>('.workspace-size')?.focus());
}
function request(action: SystemCareRequest) {
  switch (action.type) {
    case 'navigate':
      select(action.section, true, action.task);
      break;
    case 'inventory':
      if (!busy.value) select('apps', true, action.kind, action);
      break;
    case 'refresh':
      void refresh();
      break;
    case 'cancel':
      cancel();
      break;
    case 'choose-folder':
      void chooseFolder();
      break;
    case 'clear-folder':
      if (folder.value) void refresh(null);
      break;
  }
}
const views = computed(() =>
  sections.map((s) => {
    const current = panelShown.value && section.value === s;
    const shown = visible.value && current;
    const ctx: SystemCareContext = {
      ...context.value,
      visible: shown,
      // It stays while another tab is in front. Otherwise coming back would start the task again.
      ...(current && task.value ? { guidedTask: task.value } : {}),
      ...(s === 'apps' && inventory.value
        ? { inventory: inventory.value.kind, refreshInventory: !!inventory.value.refresh }
        : {}),
      ...((s === 'apps' || s === 'performance' || s === 'storage') && data.value.apps ? { checkedApps: data.value.apps } : {}),
      ...((s === 'apps' || s === 'performance') && data.value.performance?.entries.length
        ? { checkedActivity: data.value.performance }
        : {}),
    };
    return {
      s,
      ctx,
      send: (action: SystemCareRequest) => {
        if (shown && visible.value && s === section.value && panelShown.value && ctx.revision === revision.value) request(action);
      },
    };
  }),
);
</script>
<template>
  <section
    ref="shell"
    class="system-care"
    :class="{ expanded: expanded && visible }"
    :style="scene(active)"
    aria-label="Computer Care"
    @keydown.esc="restore"
  >
    <h1 class="sr">Computer Care</h1>
    <nav role="tablist" aria-orientation="vertical" aria-label="Computer Care sections" @keydown="move">
      <button
        v-for="room in rail"
        :id="id + '-tab-' + room"
        :key="room"
        type="button"
        role="tab"
        :aria-label="rooms[room][0]"
        :aria-description="room === 'maintenance' && background?.running ? 'Monitoring on' : undefined"
        :aria-controls="id + '-panel-' + room"
        :aria-selected="active === room"
        :tabindex="active === room ? 0 : -1"
        :disabled="locked"
        @click="select(room)"
      >
        <CareIcon :name="rooms[room][1]" /><span>{{ rooms[room][0] }}</span>
        <i v-if="room === 'maintenance' && background?.running" aria-hidden="true" />
      </button>
    </nav>
    <div class="inside">
      <header>
        <button
          v-if="panelShown && active !== 'storage'"
          class="utility"
          @click="select(active, true)"
          data-testid="sc-room-back"
        >
          <AppIcon name="left" :size="17" />{{ rooms[active][0] }}
        </button>
        <button
          v-if="active !== 'overview' && ['results', 'review', 'finished'].includes(stage)"
          class="utility"
          data-testid="sc-return"
          @click="select('overview', true)"
        >
          {{ stage === 'finished' ? 'Receipt' : stage === 'review' ? 'Review' : 'Results' }}
        </button>
        <button v-if="amount && !locked && stage === 'results'" class="utility selected" @click="plan.review()">
          Review {{ bytes(amount) }}
        </button>
        <span class="grow"></span>
        <span class="sr"
          >{{ platform }} · <template v-if="stamp">Checked {{ stamp }}</template></span
        >
        <button class="utility" @click="asking = true" data-testid="sc-ask">Ask Care</button>
        <button type="button" class="utility" :aria-pressed="detailed" data-testid="sc-detailed" @click="detailed = !detailed">
          {{ detailed ? 'Simple' : 'Detailed' }}
        </button>
        <button
          v-if="active !== 'overview' && active !== 'safety'"
          type="button"
          class="utility"
          data-testid="sc-open-permissions"
          @click="select('privacy', true, 'permissions')"
        >
          Permissions
        </button>
        <button v-if="active === 'storage'" class="utility" data-testid="sc-space-preferences" @click="prefs = 'ignore'">
          Always leave
        </button>
        <SystemDetails :snapshot="snapshot" />
        <button
          class="icon-btn"
          type="button"
          aria-label="Refresh"
          title="Refresh"
          data-testid="sc-refresh"
          :disabled="busy || locked || occupied"
          @click="recheck"
        >
          <AppIcon name="retry" :size="16" />
        </button>
        <WorkspaceSize v-model="expanded" />
      </header>
      <div
        v-if="detailed || (folder && active === 'storage') || (pending === 'review' && active === 'storage')"
        class="scope care-actions"
      >
        <span>{{ platform }} · {{ stamp ? 'Checked ' + stamp : 'Checking…' }}</span>
        <button
          v-if="active !== 'storage'"
          class="btn quiet"
          type="button"
          data-testid="sc-choose-folder"
          :disabled="busy"
          @click="chooseFolder()"
        >
          Choose folder
        </button>
        <template v-if="folder"
          ><bdi class="clip">{{ folder.name }}</bdi
          ><button class="btn quiet" data-testid="sc-clear-folder" :disabled="busy" @click="refresh(null)">
            Remove folder from review
          </button>
          <label class="row"
            ><input type="checkbox" v-model="recursive" :disabled="busy" @change="refresh()" /> Include subfolders</label
          ></template
        >
        <button v-if="pending === 'review'" class="btn quiet" data-testid="sc-cancel" @click="cancel()">Cancel</button>
      </div>
      <p
        v-if="occupied && stage !== 'moving' && (active === 'overview') === (stage !== 'checking')"
        role="status"
        class="care-note"
      >
        Checks wait for your export or recording to finish.
      </p>
      <p v-if="previous && stage === 'checking'" class="care-note">
        Last checked {{ new Date(previous.at).toLocaleString() }}
        <template v-if="previous.caches != null && previous.browser != null">
          · {{ bytes(previous.caches + previous.browser) }} of cache files then</template
        >
      </p>
      <p v-if="error" class="care-note" role="alert">{{ error }}</p>
      <div
        v-for="room in rail"
        v-show="active === room"
        :key="room"
        :id="id + '-panel-' + room"
        class="scroll content"
        role="tabpanel"
        :aria-labelledby="id + '-tab-' + room"
        :aria-busy="busy"
        tabindex="0"
      >
        <CareCheck
          v-if="room === 'overview'"
          :context="{ ...context, visible: active === 'overview' && visible }"
          :enabled="!busy && !occupied"
          @request="request"
          @recovery="select('safety', true, 'recovery')"
          @guide="select('cleanup', true, 'guide')"
          @quick="select('cleanup', true, 'quick')"
        />
        <RoomScene
          v-else-if="room === active && !panelShown"
          :key="room"
          :room="room"
          :info="info"
          :disabled="busy || locked"
          :loading="stage === 'checking' && room !== 'safety'"
          @open="open"
        />
        <template v-if="room !== 'overview' && room !== 'storage' && room !== 'safety' && room === active && !panelShown">
          <button class="more" data-testid="sc-all-tools" @click="open('tools')">
            All {{ rooms[room][0] }} tools <AppIcon name="chevron" :size="16" />
          </button>
        </template>
        <template v-for="{ s, ctx, send } in views" :key="s">
          <component
            :is="panels[s]"
            :key="s === 'privacy' && ctx.visible ? s : s + accessRevision"
            v-if="room === s && visited.has(s)"
            v-show="ctx.visible && active !== 'safety'"
            :context="active === 'safety' ? { ...ctx, visible: false } : ctx"
            @request="send"
          />
        </template>
        <div v-if="room === 'safety' && active === room && panelShown" class="care-panel">
          <RecoveryPanel :context="{ ...context, guidedTask: 'recovery' }" safety @close="closeSafety" @request="request" />
        </div>
      </div>
    </div>
    <ModalDialog v-if="asking" title="Ask Care" @close="asking = false">
      <form class="care-panel" @submit.prevent="ask">
        <label
          >What can we help with?<input
            class="input"
            type="search"
            v-model="query"
            placeholder="My laptop is full"
            autofocus
            maxlength="180"
        /></label>
        <p class="hint">Only opens a tool. Your question stays on this computer.</p>
        <button class="btn primary" :disabled="!answer">
          {{ answer ? 'Open ' + rooms[answer[0]][0] : 'Try space, speed or privacy' }}
        </button>
      </form>
    </ModalDialog>
    <CarePreferences v-if="prefs" :page="prefs" @close="prefs = undefined" />
  </section>
</template>
<style scoped>
.system-care {
  height: 100%;
  display: flex;
  position: relative;
  min-width: 0;
  container: care/size;
  overflow: hidden;
}
.system-care.expanded {
  position: fixed;
  inset: 0;
  z-index: 45;
}
nav {
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  align-self: stretch;
  width: clamp(82px, 8cqw, 114px);
  margin: clamp(8px, 2cqh, 20px) 0 clamp(8px, 2cqh, 20px) clamp(8px, 1.3cqw, 20px);
  padding: clamp(4px, 0.75cqh, 10px);
  background: #ffffff18;
  border: 1px solid #ffffff3d;
  border-radius: clamp(19px, 2.4cqw, 32px);
  overflow-y: auto;
  gap: 2px;
  box-shadow: inset 0 1px 5px #fff1;
  flex: none;
}
nav button {
  display: flex;
  position: relative;
  flex-direction: column;
  flex: 1;
  align-items: center;
  justify-content: center;
  min-height: 54px;
  gap: 2px;
  line-height: 1.15;
  font-size: clamp(13px, 1cqw, 15px);
  font-weight: 550;
  letter-spacing: -0.03em;
  color: white;
  border: 1px solid transparent;
  border-radius: clamp(13px, 1.6cqw, 22px);
  white-space: nowrap;
  transition: background 0.18s;
}
nav img {
  width: clamp(30px, min(4.4cqw, 6.1cqh), 56px);
  transition: transform 0.2s;
}
nav [aria-selected='true'] {
  background: #ffffff30;
  border-color: #fff5;
}
nav [aria-selected='true'] img {
  transform: scale(1.13) translateY(-4%);
}
nav button:hover,
.utility:hover,
.more:hover {
  background: #ffffff20;
}
nav i {
  position: absolute;
  background: var(--mint);
  right: 6px;
  top: 15%;
  border-radius: 50%;
  width: 7px;
  height: 7px;
}
.inside {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
  position: relative;
}
header {
  display: flex;
  align-items: center;
  flex: none;
  gap: 5px;
  padding: clamp(5px, 1cqh, 12px) 2cqw 0;
}
.utility,
.more {
  border-radius: 16px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  font-weight: 500;
  min-height: 32px;
  padding: 5px 11px;
  color: #fffe;
}
.utility.selected,
.more {
  background: #0002;
  border: 1px solid var(--line);
}
.more {
  position: absolute;
  right: 2cqw;
  bottom: 2cqh;
  padding: 7px 14px;
}
.scope {
  padding: 5px 2cqw;
}
.content {
  min-height: 0;
  flex: 1;
  padding: clamp(6px, 1.3cqh, 20px) clamp(14px, 2.6cqw, 54px) clamp(12px, 2.6cqh, 44px);
  outline-offset: -3px;
}
@container care (max-height:680px) {
  nav {
    padding: 4px;
    margin-block: 7px;
  }
  nav button {
    min-height: 49px;
    gap: 1px;
  }
  nav img {
    width: clamp(27px, 6cqh, 40px);
  }
}
</style>
<style>
/* Shared panel layout is scoped to the Computer Care workspace. */
.system-care .care-panel,
.system-care .care-card {
  display: grid;
  align-content: start;
  grid-template-columns: minmax(0, 1fr);
  min-width: 0;
  overflow-wrap: anywhere;
}
.system-care .care-panel {
  width: 100%;
  max-width: var(--care-width);
  margin: 0 auto;
  gap: 16px;
}
.system-care .care-grid {
  display: grid;
  gap: 14px;
  grid-template-columns: repeat(auto-fit, minmax(min(260px, 100%), 1fr));
}
.system-care .care-card {
  gap: 10px;
  padding: 16px;
  border-radius: var(--r-l);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-1);
  background: var(--panel);
}
.system-care .care-list > li {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  padding: 10px 0;
}
.system-care .care-list > li + li {
  border-top: 1px solid var(--line);
}
.system-care .care-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  align-items: center;
}
.system-care .care-actions .btn {
  white-space: normal;
}
.system-care .care-value {
  font: 500 22px/1.2 var(--display);
  font-variant-numeric: tabular-nums;
}
.system-care .care-panel :is(h3, strong, summary, .label) {
  font-weight: 500;
}
.system-care .care-panel h2 {
  font-weight: 500;
}
.system-care .care-panel :is(summary, p, .hint) > svg {
  display: inline-block;
  vertical-align: middle;
  margin-right: 5px;
}
.system-care input {
  accent-color: var(--action);
}
.system-care .care-panel :is(label, .badge, .label, .btn, summary) {
  font-weight: 500;
}

@media (max-height: 740px) {
  .system-care .care-panel {
    gap: 10px;
  }
  .system-care .content[role='tabpanel'] {
    padding: 12px 16px;
  }
}
.system-care .care-panel .hint {
  line-height: 1.45;
}
.system-care .care-note {
  padding: 10px 12px;
  background: var(--tint);
  color: var(--tint-ink);
  border-radius: var(--r);
}

.system-care {
  --care-width: 2800px;
  --mint: #7dffc0;
  --ink: #fff;
  --muted: #eef8fc;
  --faint: #e0eaf0;
  --line: #ffffff42;
  --line-strong: #ffffff9a;
  --action: var(--mint);
  --action-hover: #b7ffda;
  --on-action: #092c24;
  --focus: #c6ffdd;
  --tint: #ffffff1a;
  --tint-ink: #fff;
  --warn: #ffebae;
  --warn-tint: #442705a6;
  --danger: #ffb6b6;
  --danger-tint: #541522;
  --r-l: 22px;
  --r: 15px;
  --panel: color-mix(in srgb, var(--edge) 55%, transparent);
  --canvas: #031b313d;
  --raised: var(--edge);
  --stage: var(--edge);
  --sunken: #03162a55;
  color-scheme: dark;
  color: white;
  background-color: var(--base);
  background-image:
    radial-gradient(ellipse at 75% 45%, var(--light), transparent 58%),
    linear-gradient(112deg, var(--edge), transparent 78%, #0002);
  transition: background-color 0.32s;
}
.system-care header :is(.icon-btn, .workspace-size) {
  color: #fff;
  min-height: 31px;
  height: 31px;
  width: 32px;
  padding: 0;
  opacity: 0.9;
}
.system-care .btn:not(.danger, .primary) {
  color: white;
}
.system-care .scene-cta,
.system-care .btn.primary {
  background: #fff;
  color: var(--edge);
  border: 1px solid #fff;
  box-shadow: 0 10px 24px #0002;
}
.system-care .scene-cta {
  padding: clamp(13px, 2cqh, 21px) clamp(20px, 2.4cqw, 36px);
  font: 600 clamp(16px, 1.5cqw, 21px)/1.2 var(--display);
  letter-spacing: -0.02em;
  border-radius: clamp(15px, 1.5cqw, 21px);
  transition:
    background 0.18s,
    transform 0.18s;
}
.system-care :is(.scene-cta, .btn.primary):enabled:hover {
  background: #dcffe9;
  transform: translateY(-1px);
}
.system-care .care-panel :is(.hint, .description, small, .badge) {
  font-size: max(13px, 0.92em);
}
.system-care :is(input, select, textarea) {
  color: white;
  background-color: var(--edge);
}
.system-care input[type='checkbox'] {
  accent-color: var(--mint);
}
.system-care .care-panel .overview:not(.welcome) {
  display: none;
}
.system-care select option {
  background: var(--edge);
  color: white;
}
.system-care :focus-visible {
  outline: 3px solid var(--focus);
  outline-offset: 2px;
}
@media (prefers-reduced-motion: no-preference) {
  :root:not([data-motion='reduced'])
    .system-care
    :is(
      nav [aria-selected='true'],
      .room-scene .icon-frame,
      .room-scene .fact,
      .tasks .choice,
      .tasks .trail h2,
      .drive-view .block,
      .hidden-space header,
      .scope-prompt,
      .tool-trigger
    )
    > .care-object {
    animation: care-arrive 360ms cubic-bezier(0.22, 0.72, 0.28, 1) var(--arrival, 0ms) backwards;
  }
  .system-care :is(.fact, .choice, .block):nth-child(2) > .care-object {
    --arrival: 35ms;
  }
  .system-care :is(.fact, .choice, .block):nth-child(n + 3) > .care-object {
    --arrival: 70ms;
  }
}
@keyframes care-arrive {
  from {
    translate: 0 5%;
    scale: 0.92;
    rotate: -4deg;
  }
  60% {
    translate: 0 -2%;
    scale: 1.02;
    rotate: 1deg;
  }
  to {
    translate: 0 0;
    scale: 1;
    rotate: 0deg;
  }
}
@keyframes care-rise {
  from {
    opacity: 0;
    transform: translateY(14px) scale(0.98);
  }
  to {
    opacity: 1;
    transform: none;
  }
}
:root[data-theme='contrast'] .system-care {
  --panel: #050505;
  --canvas: #000;
  --raised: #111;
  --action: #fff;
  --line: white;
  --line-strong: white;
  --mint: #89ffbe;
  background: black;
}
:root[data-theme='contrast']
  .system-care
  :is(nav, .result, .care-card, .room-scene button, .utility, .source, .choice, .fact, .scene-cta) {
  border: 1px solid white;
  background: #000;
  color: white;
}
:root[data-theme='contrast'] .system-care :is(.scene-cta, .btn.primary, nav button[aria-selected='true']) {
  background: white;
  color: black;
}
@media (prefers-reduced-motion: reduce) {
  .system-care * {
    animation: none !important;
    transition: none !important;
  }
}
</style>
