<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, ref, watch, type Component } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SystemDetails from '@/components/system-care/SystemDetails.vue';
import WorkspaceSize from '@/components/WorkspaceSize.vue';
import { bytes } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { useVisible } from '@/lib/shortcuts';
import {
  isSection,
  sections,
  type InventoryKind,
  type Section,
  type SystemCareContext,
  type SystemCareRequest,
} from '@/lib/system-care/contract';
import { freshness, stale } from '@/lib/system-care/maintenance/model';
import { background } from '@/lib/system-care/maintenance/background';
import { useCareReview } from '@/lib/system-care/review';

const panels: Record<Section, { label: string; icon: IconName; view: Component }> = {
  cleanup: {
    label: 'System Cleanup',
    icon: 'layers',
    view: defineAsyncComponent(() => import('@/components/system-care/cleanup/CleanupPanel.vue')),
  },
  storage: {
    label: 'Storage',
    icon: 'folder',
    view: defineAsyncComponent(() => import('@/components/system-care/storage/StoragePanel.vue')),
  },
  apps: {
    label: 'Apps & Startup',
    icon: 'apps',
    view: defineAsyncComponent(() => import('@/components/system-care/apps/AppsPanel.vue')),
  },
  privacy: {
    label: 'Privacy',
    icon: 'shield',
    view: defineAsyncComponent(() => import('@/components/system-care/privacy/PrivacyPanel.vue')),
  },
  performance: {
    label: 'Performance',
    icon: 'sliders',
    view: defineAsyncComponent(() => import('@/components/system-care/performance/PerformancePanel.vue')),
  },
  maintenance: {
    label: 'Maintenance',
    icon: 'repair',
    view: defineAsyncComponent(() => import('@/components/system-care/maintenance/MaintenancePanel.vue')),
  },
};

const props = defineProps<{ id: string; section?: string; routeSerial?: number }>();
const visible = useVisible();
const { recursive, busy, pending, revision, folder, snapshot, error, refresh, chooseFolder, cancel } = useCareReview(
  props.id,
  visible,
);
const expanded = ref(false);
const shell = ref<HTMLElement>();
const active = ref<Section>(isSection(props.section) ? props.section : 'cleanup');
const visited = ref(new Set([active.value]));
const platform = computed(() => {
  switch (snapshot.value?.platform) {
    case 'macos':
      return 'macOS';
    case 'windows':
      return 'Windows';
    case 'linux':
      return 'Linux';
    default:
      return 'This computer';
  }
});

// Age the display in place. A timer must never refresh a folder grant or start another scan.
const expired = ref(false);
watch(
  [visible, snapshot],
  ([shown, reading], _, cleanup) => {
    if (!shown || !reading) return;
    const now = Date.now();
    expired.value = stale(reading, now);
    if (!expired.value) {
      const timer = setTimeout(
        () => {
          expired.value = true;
        },
        reading.observedAt + freshness - now,
      );
      cleanup(() => clearTimeout(timer));
    }
  },
  { immediate: true },
);
const checked = computed(() => {
  if (!snapshot.value) return '';
  const observed = new Date(snapshot.value.observedAt);
  return Number.isFinite(observed.getTime())
    ? observed.toLocaleString(undefined, {
        day: 'numeric',
        month: 'short',
        hour: 'numeric',
        minute: '2-digit',
      })
    : '';
});
const drive = computed(() => {
  const reading = snapshot.value;
  if (!reading || expired.value || reading.scratchMissing) return null;
  const { scratchFree: free, scratchCapacity: total } = reading;
  if (free == null || !Number.isFinite(free) || free < 0) return null;
  const capacity = total != null && Number.isFinite(total) && total > 0 && total >= free ? total : null;
  return { free: bytes(free), total: capacity ? bytes(capacity) : null, percent: capacity ? (free / capacity) * 100 : null };
});
const monitoring = computed(() =>
  background.value?.running
    ? background.value.lowSpace || background.value.highCpu
      ? 'Monitoring alert'
      : 'Background monitoring on'
    : undefined,
);

const inventory = ref<InventoryKind>();
const guidedTask = ref<string>();
const evidence = ref<Extract<SystemCareRequest, { type: 'checked' }>>();
watch([revision, visible], () => {
  evidence.value = undefined;
});
function select(section: string, focus = false, kind?: InventoryKind) {
  if (!isSection(section)) return;
  inventory.value = kind;
  guidedTask.value = undefined;
  visited.value.add(section);
  active.value = section;
  if (focus)
    void nextTick(() => {
      if (!visible.value) return;
      shell.value?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')?.focus();
    });
}

watch(
  () => [props.section, props.routeSerial],
  () => select(props.section ?? '', true),
);

function move(event: KeyboardEvent) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
  const keys: Record<string, number> = {
    ArrowLeft: sections.indexOf(active.value) - 1,
    ArrowRight: sections.indexOf(active.value) + 1,
    Home: 0,
    End: sections.length - 1,
  };
  const index = keys[event.key];
  if (index === undefined) return;
  event.preventDefault();
  select(sections.at(index % sections.length)!, true);
}

function restore(event: KeyboardEvent) {
  if (!expanded.value || event.defaultPrevented || event.isComposing) return;
  event.preventDefault();
  expanded.value = false;
  void nextTick(() => shell.value?.querySelector<HTMLButtonElement>('.workspace-size')?.focus());
}

// Bind requests to their origin here. Only the current, visible panel can ask for another observation.
const views = computed(() =>
  sections.map((section) => {
    const context: SystemCareContext = {
      tabId: props.id,
      ...(active.value === section && section === 'apps' && evidence.value?.apps ? { checkedApps: evidence.value.apps } : {}),
      ...(active.value === section && (section === 'performance' || section === 'apps') && evidence.value?.activity
        ? { checkedActivity: evidence.value.activity }
        : {}),
      ...(active.value === section && guidedTask.value ? { guidedTask: guidedTask.value } : {}),
      ...(section === 'apps' && inventory.value ? { inventory: inventory.value } : {}),
      visible: visible.value && active.value === section,
      revision: revision.value,
      busy: busy.value,
      folder: folder.value,
      recursive: recursive.value,
      snapshot: snapshot.value,
      error: error.value,
    };
    function request(action: SystemCareRequest) {
      if (!context.visible || !visible.value || section !== active.value || context.revision !== revision.value) return;
      switch (action?.type) {
        case 'checked':
          if (section === 'cleanup') evidence.value = action.apps || action.activity ? action : undefined;
          break;
        case 'navigate':
          select(action.section, true);
          if (action.task) guidedTask.value = action.task;
          break;
        case 'inventory':
          if ((section === 'cleanup' || (section === 'performance' && action.kind === 'startup')) && !busy.value)
            select('apps', true, action.kind);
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
    return { section, context, request };
  }),
);
</script>

<template>
  <section
    ref="shell"
    class="system-care"
    :class="{ expanded: expanded && visible }"
    aria-label="System Care"
    @keydown.esc="restore"
  >
    <header>
      <div class="scope">
        <div class="row heading">
          <h1>System Care</h1>
          <span class="local" title="On this device"><AppIcon name="desktop" :size="17" />{{ platform }}</span>
        </div>
        <span v-if="drive" class="row drive" data-testid="sc-drive">
          <svg v-if="drive.percent !== null" viewBox="0 0 32 32" width="30" height="30" aria-hidden="true">
            <circle cx="16" cy="16" r="13" fill="none" stroke="var(--line)" stroke-width="4" />
            <circle
              cx="16"
              cy="16"
              r="13"
              fill="none"
              stroke="var(--action)"
              stroke-width="4"
              transform="rotate(-90 16 16)"
              pathLength="100"
              :stroke-dasharray="drive.percent + ' 100'"
            />
          </svg>
          <span
            >Temporary drive<span class="num"
              >{{ drive.free }} free<template v-if="drive.total"> of {{ drive.total }}</template></span
            ></span
          >
        </span>
        <span class="status num" role="status" :class="{ expired: snapshot && expired && !pending }">
          <template v-if="pending === 'review'">Checking…</template>
          <template v-else-if="pending === 'choose'">Choosing a folder…</template>
          <template v-else-if="snapshot && expired"><AppIcon name="history" :size="16" />Refresh needed</template>
          <template v-else-if="checked">Checked {{ checked }}</template>
        </span>
        <div class="row controls">
          <button
            v-if="evidence && active !== 'cleanup'"
            type="button"
            class="btn"
            @click="select('cleanup', true)"
            data-testid="sc-return"
          >
            <AppIcon name="scan" :size="16" />Care Check
          </button>
          <SystemDetails :snapshot="snapshot" />
          <button
            v-if="active !== 'storage' && active !== 'maintenance'"
            type="button"
            class="icon-btn"
            :title="folder ? 'Change folder' : 'Choose folder'"
            :aria-label="folder ? 'Change folder' : 'Choose folder'"
            :disabled="busy"
            data-testid="sc-choose-folder"
            @click="chooseFolder()"
          >
            <AppIcon name="folder" :size="18" />
          </button>
          <button v-if="pending === 'review'" type="button" class="btn" data-testid="sc-cancel" @click="cancel()">Cancel</button>
          <button
            v-else
            type="button"
            class="icon-btn"
            aria-label="Refresh"
            title="Refresh"
            :disabled="busy"
            data-testid="sc-refresh"
            @click="refresh()"
          >
            <AppIcon name="retry" :size="18" />
          </button>
          <WorkspaceSize v-model="expanded" />
        </div>
      </div>
      <div v-if="folder" class="summary">
        <span class="row selected">
          <AppIcon name="folder" :size="15" /><bdi class="clip">{{ active === 'storage' ? folder.name : 'Folder selected' }}</bdi>
          <button
            type="button"
            class="icon-btn"
            :disabled="busy"
            aria-label="Remove folder from review"
            title="Remove folder from review"
            data-testid="sc-clear-folder"
            @click="refresh(null)"
          >
            <AppIcon name="close" :size="14" />
          </button>
        </span>

        <label class="row"
          ><input type="checkbox" v-model="recursive" :disabled="busy" @change="refresh()" /> Include subfolders</label
        >
      </div>
      <nav role="tablist" aria-label="System Care sections" @keydown="move">
        <button
          v-for="section in sections"
          :id="`${id}-tab-${section}`"
          :key="section"
          type="button"
          role="tab"
          :aria-controls="`${id}-panel-${section}`"
          :aria-selected="active === section"
          :aria-description="section === 'maintenance' ? monitoring : undefined"
          :tabindex="active === section ? 0 : -1"
          @click="select(section)"
        >
          <span class="symbol" :title="section === 'maintenance' ? monitoring : undefined">
            <svg
              v-if="section === 'cleanup' || section === 'performance'"
              width="22"
              height="22"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.6"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path
                v-if="section === 'cleanup'"
                d="M10 5Q11 12 18 13Q11 14 10 21Q9 14 2 13Q9 12 10 5ZM18 3Q18.6 6.4 22 7Q18.6 7.6 18 11Q17.4 7.6 14 7Q17.4 6.4 18 3Z"
              />
              <path
                v-else
                d="M4.6 18a9 9 0 1 1 14.8 0M12 14l5-5M10.5 14a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0M6 13h.8M12 7v.8M18 13h-.8"
              />
            </svg>
            <AppIcon v-else :name="panels[section].icon" :size="23" />
            <i
              v-if="section === 'maintenance' && monitoring"
              class="monitor"
              :class="{ warning: background?.lowSpace || background?.highCpu }"
              aria-hidden="true"
            />
          </span>
          {{ panels[section].label }}
        </button>
      </nav>
    </header>
    <p v-if="error" class="problem" role="alert">{{ error }}</p>
    <div
      v-for="{ section, context, request } in views"
      v-show="active === section"
      :id="`${id}-panel-${section}`"
      :key="section"
      class="scroll content"
      role="tabpanel"
      :aria-labelledby="`${id}-tab-${section}`"
      :aria-busy="busy"
      tabindex="0"
    >
      <component :is="panels[section].view" v-if="visited.has(section)" :context="context" @request="request" />
    </div>
  </section>
</template>

<style scoped>
.system-care {
  /* The header and the panels share both edges. Only a very wide screen reaches this. */
  --care-width: 2800px;
  display: flex;
  flex-direction: column;
  height: 100%;
  min-width: 0;
  overflow: auto;
  container-type: inline-size;
  background: var(--canvas);
}
.expanded {
  position: fixed;
  inset: 0;
  z-index: 45;
}

header {
  background: var(--panel);
  border-bottom: 1px solid var(--line);
  padding: 10px clamp(14px, 2cqw, 28px) 0;
}
.scope,
.summary,
nav {
  max-width: var(--care-width);
  margin: 0 auto;
}
.scope,
.summary {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px clamp(12px, 2cqw, 24px);
}
.heading {
  gap: 12px;
}
h1 {
  font-size: 21px;
  font-weight: 500;
  letter-spacing: -0.03em;
}
.local,
.status {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--muted);
  font-size: 12px;
}
.local {
  padding: 4px 8px;
  color: var(--tint-ink);
  background: var(--tint);
  border-radius: var(--r-s);
}
.drive {
  line-height: 1.35;
  font-size: 12px;
  color: var(--muted);
}
.drive .num {
  display: block;
  color: var(--ink);
  font-weight: 500;
}
.status {
  margin-left: auto;
}
.expired {
  color: var(--warn);
}
.controls {
  gap: 4px;
  flex-wrap: wrap;
}
.summary {
  padding-top: 6px;
  font-size: 13px;
}
.selected {
  gap: 6px;
  max-width: min(60cqw, 320px);
  color: var(--tint-ink);
}
.selected svg {
  flex: none;
}
.selected .icon-btn {
  height: 26px;
  width: 26px;
}
nav {
  display: grid;
  grid-template-columns: repeat(6, auto);
  margin-top: 6px;
  gap: 4px;
}
nav button {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 46px;
  padding: 6px;
  color: var(--muted);
  border-radius: var(--r) var(--r) 0 0;
  font-size: clamp(13px, 1.35cqw, 14px);
  font-weight: 450;
  white-space: nowrap;
  transition:
    background var(--fast),
    color var(--fast);
}
.symbol {
  position: relative;
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
}
.monitor {
  position: absolute;
  right: -2px;
  top: -1px;
  width: 9px;
  height: 9px;
  border-radius: 50%;
  border: 1px solid var(--panel);
  background: var(--action);
}
.monitor.warning {
  background: var(--qh-amber);
}
nav button:hover {
  background: var(--canvas);
  color: var(--ink);
}
nav button[aria-selected='true'] {
  color: var(--action);
  background: linear-gradient(to top, var(--tint), transparent);
  font-weight: 500;
}
nav button[aria-selected='true']::after {
  content: '';
  position: absolute;
  bottom: -1px;
  inset-inline: 0;
  height: 3px;
  background: currentColor;
  border-radius: 3px 3px 0 0;
}
.problem {
  background: var(--warn-tint);
  color: var(--warn);
  padding: 10px 20px;
}
.content {
  flex: 1;
  min-height: 220px;
  padding: clamp(14px, 2cqw, 28px);
  outline-offset: -2px;
}
@media (max-height: 740px) {
  header {
    padding-inline: 16px;
  }
}
@container (min-width:1500px) {
  nav {
    grid-template-columns: repeat(6, minmax(0, 1fr));
  }
}
@container (max-width:870px) {
  .drive {
    display: none;
  }
  nav button {
    flex-direction: column;
    gap: 2px;
    padding: 6px 2px;
    font-size: 12px;
  }
}
@container (max-width:695px) {
  .controls {
    margin-left: auto;
  }
  .status {
    order: 1;
    flex-basis: 100%;
  }
  nav {
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 2px;
  }
  nav button {
    flex-direction: row;
    gap: 4px;
    white-space: normal;
    min-height: 36px;
  }
}
@container (max-width:440px) {
  .controls {
    margin-left: 0;
  }
  nav button {
    flex-direction: column;
    overflow-wrap: anywhere;
  }
}
</style>

<style>
/* Shared panel layout is scoped to the System Care workspace. */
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
</style>
