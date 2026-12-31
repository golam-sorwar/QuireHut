<script lang="ts">
import { reactive } from 'vue';
import type { DevToolId } from '@/lib/devtools/catalogue';

// These shortcuts are not app sidebar tool IDs. Keep them only while the window is open.
const sessionPins = reactive(new Set<DevToolId>());
</script>

<script setup lang="ts">
/** Developer workspaces share a sidebar and keep their drafts when switching tools. */
import { defineAsyncComponent, computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import { apiFrame } from '@/components/devtools/api/frame';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import WorkspaceSize from '@/components/WorkspaceSize.vue';
import type JsonStudio from '@/components/studio/JsonStudio.vue';
import type TextTransformWorkspace from '@/components/devtools/TextTransformWorkspace.vue';
import type { TransformKind } from '@/components/devtools/TextTransformWorkspace.vue';
import type UtilitiesWorkspace from '@/components/devtools/UtilitiesWorkspace.vue';
import type DiagnosticsWorkspace from '@/components/devtools/DiagnosticsWorkspace.vue';
import type DesignWorkspace from '@/components/devtools/DesignWorkspace.vue';
import type CodesWorkspace from '@/components/devtools/CodesWorkspace.vue';
import type { IconName } from '@/lib/icons';
import { prepareTransfer } from '@/lib/devtools/transfers';
import { tabs as workTabs, unsaved } from '@/lib/store';
import { useVisible } from '@/lib/shortcuts';
import { devToolById, searchDevTools } from '@/lib/devtools/catalogue';
import { loadPart, partOf, ready, type DevPart } from '@/lib/devtools/parts';
import {
  compatibleDiagnosticsMode,
  compatibleTextUtilitiesMode,
  ownerToolForDiagnosticsMode,
  ownerToolForTextUtilitiesMode,
  resolveTaskSearch,
  type DiagnosticsMode,
  type TextUtilitiesMode,
} from '@/lib/devtools/navigation';

const props = withDefaults(
  defineProps<{
    id?: string;
    initialTool?: DevToolId;
    studioMode?: string;
    routeSerial?: number;
  }>(),
  {
    id: 'devtools',
    initialTool: 'structured',
  },
);

const SampleData = defineAsyncComponent(() => import('@/components/devtools/api/SampleData.vue'));
const MockServer = defineAsyncComponent(() => import('@/components/devtools/api/MockServer.vue'));
const ServerStatus = defineAsyncComponent(() => import('@/components/devtools/api/ServerStatus.vue'));
const SendRequest = defineAsyncComponent(() => import('@/components/devtools/api/SendRequest.vue'));
const pendingAnswer = ref<string>();
function viewResponse(body: string) {
  if (dirtyMap.json) pendingAnswer.value = body;
  else inspect(body);
}
function inspect(body: string) {
  pendingAnswer.value = undefined;
  selectTool('structured');
  whenShown(() => jsonStudio.value?.inspectResponse(body));
}
const expanded = ref(false);
const visible = useVisible();
const panel = ref<HTMLElement>();

function restore(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || !expanded.value) return;
  event.preventDefault();
  expanded.value = false;
  void nextTick(() => panel.value?.querySelector<HTMLButtonElement>('.workspace-size')?.focus());
}

const searchQuery = ref('');
const activeToolId = ref<DevToolId>(props.initialTool === 'codegen' ? 'structured' : props.initialTool);
const pinButton = ref<HTMLButtonElement>();
const pinTarget = ref<DevToolId>();

const apiTitle = ref('');
watch(
  [activeToolId, apiTitle],
  ([tool, title]) => {
    const tab = workTabs.find((t) => t.id === props.id);
    if (tab?.kind === 'tool' && tab.tool === 'developer-tools')
      tab.title = tool === 'api' ? title || 'API Studio' : 'Developer Tools';
  },
  { immediate: true },
);
const jsonStudio = ref<InstanceType<typeof JsonStudio>>();
const textWorkspace = ref<InstanceType<typeof TextTransformWorkspace>>();
const utilWorkspace = ref<InstanceType<typeof UtilitiesWorkspace>>();
const diagWorkspace = ref<InstanceType<typeof DiagnosticsWorkspace>>();
const designWorkspace = ref<InstanceType<typeof DesignWorkspace>>();
const codesWorkspace = ref<InstanceType<typeof CodesWorkspace>>();

const wanted = computed(() => partOf(activeToolId.value));
/** The tool drawn last. It stays until the next one is there, so nothing flashes in between. */
const held = ref<DevPart>();
const slow = ref(false);
const failed = ref(false);
const shown = computed<DevPart | undefined>(() => {
  if (ready[wanted.value]) return wanted.value;
  return slow.value || failed.value ? undefined : held.value;
});
let patience: ReturnType<typeof setTimeout> | undefined;
let afterwards: (() => void) | undefined;
let closed = false;

async function openPart() {
  const part = wanted.value;
  clearTimeout(patience);
  slow.value = failed.value = false;
  if (!ready[part]) {
    patience = setTimeout(() => (slow.value = true), 200);
    const there = await loadPart(part);
    // Another tool was chosen, or the tab was closed, in the meantime.
    if (part !== wanted.value || closed) return;
    clearTimeout(patience);
    slow.value = false;
    failed.value = !there;
    if (!there) return;
  }
  held.value = part;
}

/** Runs something in the chosen tool as soon as it is drawn, also when it has to be loaded first. */
function whenShown(action: () => void) {
  afterwards = action;
  void nextTick(finish);
}
function finish() {
  if (closed || held.value !== wanted.value) return;
  const action = afterwards;
  afterwards = undefined;
  action?.();
}
watch(held, finish, { flush: 'post' });

/** The button that was pressed is gone afterwards, so the focus moves into the tool. */
async function retry() {
  const next = afterwards;
  afterwards = () => {
    panel.value?.querySelector<HTMLButtonElement>('.workspace-size')?.focus();
    next?.();
  };
  await openPart();
}

onBeforeUnmount(() => {
  closed = true;
  clearTimeout(patience);
});

const jsonActive = computed(() => shown.value === 'json');
const textActive = computed(() => shown.value === 'text');
const utilActive = computed(() => shown.value === 'utilities');
const diagActive = computed(() => shown.value === 'diagnostics');
const designActive = computed(() => shown.value === 'design');
const emailActive = computed(() => shown.value === 'email');
const codesActive = computed(() => shown.value === 'codes');
const apiActive = computed(() => shown.value === 'api');
watch(wanted, () => void openPart(), { immediate: true, flush: 'sync' });
// The studio takes the whole window, so it does that only once it is there.
watch(
  [visible, apiActive],
  ([seen, api]) => {
    if (seen && api) apiFrame.value = props.id;
    else if (apiFrame.value === props.id) apiFrame.value = '';
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  if (apiFrame.value === props.id) apiFrame.value = '';
});

const dirtyMap = reactive({
  api: false,
  json: false,
  text: false,
  util: false,
  diag: false,
  design: false,
  codes: false,
});

const textMode = ref<'transform' | 'lines'>('transform');
const utilMode = ref<'regex' | 'uuid' | 'timestamp' | 'cron'>('regex');
const diagMode = ref<DiagnosticsMode>(activeToolId.value === 'http-jwt' ? 'jwt' : 'env-compare');
const requestedTransform = ref<TransformKind>();
const transformSerial = ref(0);

const lastTextUtilMode = reactive<{ text?: TextUtilitiesMode; utilities?: TextUtilitiesMode }>({});
const lastDiagMode = reactive<{ 'logs-env'?: DiagnosticsMode; 'http-jwt'?: DiagnosticsMode }>({});

const u05RevealSecrets = ref(false);
const u06RevealHarSecrets = ref(false);
const u06RevealHarBodies = ref(false);

watch(
  () => diagWorkspace.value?.revealSecrets,
  (v) => {
    if (typeof v === 'boolean') u05RevealSecrets.value = v;
  },
);
watch(u05RevealSecrets, (v) => {
  if (diagWorkspace.value) diagWorkspace.value.revealSecrets = v;
});
watch(
  () => diagWorkspace.value?.harRevealSecrets,
  (v) => {
    if (typeof v === 'boolean') u06RevealHarSecrets.value = v;
  },
);
watch(u06RevealHarSecrets, (v) => {
  if (diagWorkspace.value) diagWorkspace.value.harRevealSecrets = v;
});
watch(
  () => diagWorkspace.value?.harRevealBodies,
  (v) => {
    if (typeof v === 'boolean') u06RevealHarBodies.value = v;
  },
);
watch(u06RevealHarBodies, (v) => {
  if (diagWorkspace.value) diagWorkspace.value.harRevealBodies = v;
});

function hideSensitiveReveals() {
  u05RevealSecrets.value = false;
  u06RevealHarSecrets.value = false;
  u06RevealHarBodies.value = false;
  if (diagWorkspace.value) {
    diagWorkspace.value.revealSecrets = false;
    diagWorkspace.value.harRevealSecrets = false;
    diagWorkspace.value.harRevealBodies = false;
  }
}

function selectTextUtilitiesMode(mode: TextUtilitiesMode) {
  const owner = ownerToolForTextUtilitiesMode(mode);
  const previous = activeToolId.value;
  if (previous === 'logs-env' || previous === 'http-jwt') hideSensitiveReveals();
  if (mode === 'transform' || mode === 'lines') {
    textMode.value = mode;
    lastTextUtilMode.text = mode;
  } else {
    utilMode.value = mode;
    lastTextUtilMode.utilities = mode;
  }
  activeToolId.value = owner;
  expanded.value = expanded.value && (previous === 'text' || previous === 'utilities');
  whenShown(() => panel.value?.querySelector<HTMLButtonElement>(`[data-mode-id="${mode}"]`)?.focus());
}

function selectDiagnosticsMode(mode: DiagnosticsMode) {
  const owner = ownerToolForDiagnosticsMode(mode);
  hideSensitiveReveals();
  diagMode.value = mode;
  lastDiagMode[owner] = mode;
  const previous = activeToolId.value;
  activeToolId.value = owner;
  expanded.value = expanded.value && (previous === 'logs-env' || previous === 'http-jwt');
  whenShown(() => panel.value?.querySelector<HTMLButtonElement>(`[data-mode-id="${mode}"]`)?.focus());
}

function handleOpenTimestamp(seconds: string) {
  const transfer = prepareTransfer({
    sourceTool: activeToolId.value,
    sourceLabel: activeTool.value.title,
    destinationTool: 'utilities',
    destinationMode: 'timestamp',
    kind: 'timestamp',
    summary: 'Unix time in seconds',
    content: seconds,
  });
  if (!transfer.ok) return;
  hideSensitiveReveals();
  utilMode.value = 'timestamp';
  lastTextUtilMode.utilities = 'timestamp';
  activeToolId.value = 'utilities';
  whenShown(() => utilWorkspace.value?.inspectSeconds(transfer.payload.content));
}

function selectTool(id: DevToolId) {
  pinTarget.value = undefined;
  const nextId: DevToolId = id === 'codegen' ? 'structured' : id;
  if (activeToolId.value !== nextId) hideSensitiveReveals();
  afterwards = undefined;
  expanded.value = false;
  activeToolId.value = nextId;

  const resolved = resolveTaskSearch(nextId, searchQuery.value);
  if (resolved?.kind === 'text-utilities') {
    if (resolved.mode === 'transform' || resolved.mode === 'lines') {
      textMode.value = resolved.mode;
      lastTextUtilMode.text = resolved.mode;
      if (resolved.transform) {
        requestedTransform.value = resolved.transform;
        transformSerial.value += 1;
      }
    } else {
      utilMode.value = resolved.mode;
      lastTextUtilMode.utilities = resolved.mode;
    }
  } else if (nextId === 'text' || nextId === 'utilities') {
    const mode = compatibleTextUtilitiesMode(nextId, lastTextUtilMode[nextId]);
    if (mode === 'transform' || mode === 'lines') textMode.value = mode;
    else utilMode.value = mode;
  } else if (resolved?.kind === 'diagnostics') {
    diagMode.value = resolved.mode;
    lastDiagMode[ownerToolForDiagnosticsMode(resolved.mode)] = resolved.mode;
  } else if (nextId === 'logs-env' || nextId === 'http-jwt') {
    diagMode.value = compatibleDiagnosticsMode(nextId, lastDiagMode[nextId]);
  } else if (resolved?.kind === 'json') {
    whenShown(() => jsonStudio.value?.route(resolved.studioMode));
  }
}

watch([() => props.initialTool, () => props.routeSerial], ([next]) => {
  selectTool(next);
  if (next === 'codegen' || next === 'structured') {
    whenShown(() => jsonStudio.value?.route(props.studioMode === 'compare' ? 'compare' : next));
  }
  if (!filteredTools.value.some((tool) => tool.id === next)) searchQuery.value = '';
});

const filteredTools = computed(() =>
  searchDevTools(searchQuery.value).sort((a, b) => Number(sessionPins.has(b.id)) - Number(sessionPins.has(a.id))),
);
const tabStop = computed(() => {
  const target = pinTarget.value ?? activeToolId.value;
  return filteredTools.value.find((tool) => tool.id === target)?.id ?? filteredTools.value[0]?.id;
});
const activeTool = computed(() => devToolById(activeToolId.value));
const toolIcons: Record<DevToolId, IconName> = {
  structured: 'braces',
  codegen: 'code',
  text: 'text',
  utilities: 'sliders',
  'logs-env': 'doc',
  'http-jwt': 'shield',
  design: 'contrast',
  email: 'mail',
  api: 'code',
  codes: 'grid',
};

function togglePin(id: DevToolId, event: MouseEvent) {
  pinTarget.value = id;
  if (!sessionPins.delete(id)) sessionPins.add(id);
  // Moving a focused button in the list can drop focus to the document.
  const button = event.currentTarget as HTMLButtonElement;
  void nextTick(() => button.focus());
}

function onSidebarKeydown(event: KeyboardEvent, index: number) {
  if (event.key === 'Escape' && pinTarget.value) {
    event.preventDefault();
    pinTarget.value = undefined;
    pinButton.value?.focus();
    return;
  }
  const list = filteredTools.value;
  if (list.length === 0) return;
  let nextIndex: number | null = null;
  if (event.key === 'ArrowDown' || event.key === 'ArrowRight') nextIndex = (index + 1) % list.length;
  else if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') nextIndex = (index - 1 + list.length) % list.length;
  else if (event.key === 'Home') nextIndex = 0;
  else if (event.key === 'End') nextIndex = list.length - 1;
  if (nextIndex === null) return;
  event.preventDefault();
  const next = list[nextIndex];
  if (next) {
    if (pinTarget.value) pinTarget.value = next.id;
    else selectTool(next.id);
    document.getElementById(`devtool-tab-${next.id}`)?.focus();
  }
}

unsaved.set(props.id, () => Object.values(dirtyMap).some(Boolean));
onBeforeUnmount(() => unsaved.delete(props.id));

function loadExampleForActiveTool() {
  if (textActive.value) textWorkspace.value?.loadExample();
  else if (utilActive.value) utilWorkspace.value?.loadExample();
  else if (diagActive.value) diagWorkspace.value?.loadExample();
  else if (designActive.value) designWorkspace.value?.loadExample();
  else if (codesActive.value) codesWorkspace.value?.loadExample();
}

async function handleExplicitCopy() {
  if (textActive.value) await textWorkspace.value?.copyOutput();
  else if (utilActive.value) await utilWorkspace.value?.copyOutput();
  else if (diagActive.value) await diagWorkspace.value?.copyOutput();
  else if (designActive.value) await designWorkspace.value?.copyOutput();
  else if (codesActive.value) await codesWorkspace.value?.copyOutput();
}

defineExpose({
  activeToolId,
  u05RevealSecrets,
  u06RevealHarSecrets,
  u06RevealHarBodies,
  loadExampleForActiveTool,
  handleExplicitCopy,
});
</script>

<template>
  <section class="devtools-shell" :class="{ 'api-focus': activeToolId === 'api' }" aria-label="Developer Tools Workspace">
    <header :inert="expanded" class="devtools-header">
      <div class="row wrap">
        <h1>Developer Tools</h1>
        <span class="chip">On this computer</span>
        <span class="muted header-note">Clipboard never read or written automatically</span>
      </div>
    </header>

    <div class="devtools-body">
      <aside :inert="expanded" class="devtools-sidebar scroll" aria-label="Developer tool picker">
        <div class="sidebar-search">
          <label class="sr" for="devtools-search">Search developer tools</label>
          <input
            id="devtools-search"
            v-model="searchQuery"
            type="search"
            class="input"
            placeholder="Search tools…"
            data-testid="devtools-search-input"
          />
        </div>

        <div class="row pin-controls">
          <span v-if="pinTarget" class="muted">This session only</span>
          <span v-else class="sidebar-label">Tools · {{ filteredTools.length }}</span>
          <button
            ref="pinButton"
            type="button"
            class="btn quiet"
            :title="pinTarget ? 'Finish pinning tools' : 'Pin tools for this session'"
            @click="pinTarget = pinTarget ? undefined : activeToolId"
          >
            <AppIcon :name="pinTarget ? 'check' : 'pin'" :size="16" />{{ pinTarget ? 'Done' : 'Pin tools' }}
          </button>
        </div>
        <div
          class="tool-list"
          :role="pinTarget ? 'toolbar' : 'tablist'"
          aria-orientation="vertical"
          :aria-label="pinTarget ? 'Pin tools for this session' : 'Developer tools'"
        >
          <button
            v-for="(tool, index) in filteredTools"
            :id="`devtool-tab-${tool.id}`"
            :key="tool.id"
            type="button"
            :role="pinTarget ? undefined : 'tab'"
            :aria-selected="pinTarget ? undefined : activeToolId === tool.id"
            :aria-controls="pinTarget ? undefined : 'devtool-panel'"
            :aria-pressed="pinTarget ? sessionPins.has(tool.id) : undefined"
            :title="pinTarget ? `${sessionPins.has(tool.id) ? 'Unpin' : 'Pin'} ${tool.title}` : undefined"
            :tabindex="tabStop === tool.id ? 0 : -1"
            class="tool-item"
            :class="{ active: pinTarget ? sessionPins.has(tool.id) : activeToolId === tool.id }"
            :data-testid="`tool-tab-${tool.id}`"
            @click="pinTarget ? togglePin(tool.id, $event) : selectTool(tool.id)"
            @keydown="onSidebarKeydown($event, index)"
          >
            <span class="tool-icon"><AppIcon :name="toolIcons[tool.id]" :size="17" /></span>
            <span class="tool-text">
              <span class="tool-title">{{ tool.title }}</span>
              <span class="tool-cat">{{ tool.category }}</span>
            </span>
            <AppIcon
              v-if="pinTarget || sessionPins.has(tool.id)"
              name="pin"
              :size="17"
              :class="{ pinned: sessionPins.has(tool.id) }"
            />
            <span v-if="!pinTarget && sessionPins.has(tool.id)" class="sr">Pinned for this session</span>
          </button>
        </div>

        <p v-if="filteredTools.length === 0" class="muted empty-search" role="status">
          No matching tool. Clear the filter to show all tools.
        </p>
      </aside>

      <div
        id="devtool-panel"
        ref="panel"
        class="devtools-main"
        :class="{ 'mail-main': emailActive, expanded: expanded && visible }"
        :inert="!!shown && shown !== wanted"
        :aria-busy="shown !== wanted && !failed"
        role="tabpanel"
        aria-labelledby="devtool-title"
        @keydown.esc="restore"
      >
        <h2 v-if="apiActive" id="devtool-title" class="sr">API Studio</h2>
        <WorkspaceSize v-if="apiActive" v-model="expanded" class="api-size" />
        <KeepAlive
          ><component
            :is="ready.api"
            v-if="apiActive && ready.api"
            recoverable
            @project-name="apiTitle = $event"
            @exit="selectTool('structured')"
            @dirty="dirtyMap.api = $event"
          >
            <template #samples="{ project }"><SampleData :project="project" /></template>
            <template #server="{ project }"><MockServer :project="project" /></template>
            <template #serverStatus="{ project }"><ServerStatus :project="project" /></template>
            <template #send="props"><SendRequest v-bind="props" @json="viewResponse" /></template> </component
        ></KeepAlive>
        <!-- Protected Email Sandbox topbar & view (unchanged). A tool that is not there yet has the same topbar. -->
        <template v-if="emailActive || slow || failed">
          <div class="tool-topbar fit-760">
            <div class="stack topbar-info">
              <div class="row wrap">
                <h2 id="devtool-title">{{ activeTool.title }}</h2>
                <span v-if="emailActive" class="privacy-badge warn" data-testid="email-privacy-badge"
                  >On this computer — never delivers</span
                >
              </div>
              <p class="hint">{{ activeTool.summary }}</p>
            </div>
            <div class="row">
              <WorkspaceSize v-model="expanded" />
            </div>
          </div>
          <component :is="ready.email" v-if="emailActive && ready.email" />
          <div v-else-if="failed" class="stack tool-missing" role="alert">
            <p>
              {{ activeTool.title }} didn’t open. What you typed in other tools is still there. If trying again doesn’t help, save
              your work and restart QuireHut.
            </p>
            <button type="button" class="btn" data-testid="tool-retry" @click="retry">Try again</button>
          </div>
          <p v-else-if="slow" class="muted" role="status">Opening {{ activeTool.title }}…</p>
        </template>

        <!-- Protected JSON Studio (unchanged) -->
        <KeepAlive>
          <component
            :is="ready.json"
            v-if="jsonActive && ready.json"
            ref="jsonStudio"
            :initial="props.studioMode === 'compare' ? 'compare' : props.initialTool"
            @dirty="dirtyMap.json = $event"
          >
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </component>
        </KeepAlive>

        <!-- Redesigned Text & Utilities -->
        <KeepAlive>
          <component
            :is="ready.text"
            v-if="textActive && ready.text"
            ref="textWorkspace"
            :active-mode="textMode"
            :requested-transform="requestedTransform"
            :transform-serial="transformSerial"
            @select-mode="selectTextUtilitiesMode"
            @dirty="dirtyMap.text = $event"
          >
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </component>
        </KeepAlive>
        <KeepAlive>
          <component
            :is="ready.utilities"
            v-if="utilActive && ready.utilities"
            ref="utilWorkspace"
            :active-mode="utilMode"
            @select-mode="selectTextUtilitiesMode"
            @dirty="dirtyMap.util = $event"
          >
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </component>
        </KeepAlive>

        <!-- Redesigned Diagnostics -->
        <KeepAlive>
          <component
            :is="ready.diagnostics"
            v-if="diagActive && ready.diagnostics"
            ref="diagWorkspace"
            :active-mode="diagMode"
            @select-mode="selectDiagnosticsMode"
            @dirty="dirtyMap.diag = $event"
            @open-timestamp="handleOpenTimestamp"
          >
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </component>
        </KeepAlive>

        <!-- Redesigned Design & Web Helpers -->
        <KeepAlive>
          <component
            :is="ready.design"
            v-if="designActive && ready.design"
            ref="designWorkspace"
            @dirty="dirtyMap.design = $event"
          >
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </component>
        </KeepAlive>

        <!-- Redesigned QR & Barcodes -->
        <KeepAlive>
          <component :is="ready.codes" v-if="codesActive && ready.codes" ref="codesWorkspace" @dirty="dirtyMap.codes = $event">
            <template #size><WorkspaceSize v-model="expanded" /></template>
          </component>
        </KeepAlive>
      </div>
    </div>
    <ModalDialog v-if="pendingAnswer !== undefined" title="Replace the JSON input?" @close="pendingAnswer = undefined">
      <p>JSON Studio already has work in it. Opening this answer replaces the current input.</p>
      <div class="row">
        <button type="button" class="btn" @click="pendingAnswer = undefined">Keep current input</button>
        <button type="button" class="btn" @click="inspect(pendingAnswer)">Replace input</button>
      </div>
    </ModalDialog>
  </section>
</template>

<style scoped>
.devtools-shell {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  overflow: auto;
  background: var(--canvas);
  color: var(--ink);
}

.devtools-main.expanded {
  position: fixed;
  inset: 0;
  z-index: 45;
  background: var(--canvas);
  padding: 16px;
}

.mail-main > .tool-topbar {
  flex: none;
}

.mail-main > .email-sandbox {
  flex: 1 0 440px;
  height: 0;
}

.devtools-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 16px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
  flex: none;
}

.header-note {
  font-size: 12.5px;
}

.chip {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11.5px;
  font-weight: 600;
  background: var(--tint);
  color: var(--tint-ink);
}

.chip.subtle {
  background: var(--sunken);
  color: var(--muted);
}

.devtools-body {
  display: grid;
  grid-template-columns: 228px minmax(0, 1fr);
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.devtools-sidebar {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  background: var(--panel);
  border-right: 1px solid var(--line);
  min-height: 0;
}

.pin-controls {
  justify-content: space-between;
  font-size: var(--text-s);
}

.pin-controls .btn {
  min-height: 28px;
  padding: 0 6px;
  font-size: inherit;
}

.pinned {
  color: var(--action);
  fill: currentColor;
}

.sidebar-label {
  padding: 2px 2px 0;
  color: var(--muted);
  font-size: 11px;
  font-weight: 650;
  letter-spacing: 0.05em;
  text-transform: uppercase;
}

.tool-list {
  display: grid;
  gap: 4px;
}

.tool-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 6px 8px;
  border-radius: var(--r);
  border: 1px solid transparent;
  text-align: left;
  transition:
    background var(--fast),
    border-color var(--fast);
}

.tool-item:hover {
  background: var(--sunken);
}

.tool-item.active {
  background: var(--tint);
  color: var(--tint-ink);
  border-color: var(--action);
}

.tool-icon {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  flex: none;
  border-radius: 8px;
  background: var(--sunken);
  color: var(--muted);
}

.tool-item.active .tool-icon {
  background: var(--panel);
  color: var(--action);
}

.tool-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  flex: 1;
}

.tool-title {
  font-size: 13px;
  line-height: 1.2;
}

.tool-cat {
  font-size: 11px;
  color: var(--muted);
}

.empty-search {
  font-size: 12.5px;
  padding: 8px 4px;
}

.devtools-main {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px 16px;
  min-height: 0;
  min-width: 0;
  overflow: auto;
}

.tool-topbar {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px 12px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--line);
  flex: none;
}

.stack.topbar-info {
  flex: 1 1 280px;
  gap: 4px;
  min-width: 0;
}

.tool-topbar > .row {
  flex: none;
}

.tool-missing {
  justify-items: start;
  max-width: 60ch;
}

.wrap {
  flex-wrap: wrap;
}

.privacy-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 9px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 600;
}

.privacy-badge.warn {
  background: var(--warn-tint);
  color: var(--warn);
}

@media (max-width: 1250px) {
  .devtools-body {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(200px, 1fr);
    overflow: auto;
  }
  .devtools-sidebar {
    flex-direction: row;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 10px;
    padding: 8px 12px;
    border-right: 0;
    border-bottom: 1px solid var(--line);
    min-height: 96px;
    max-height: 34vh;
    overflow-y: auto;
  }
  .sidebar-search {
    flex: 1 1 190px;
    max-width: 260px;
  }
  .sidebar-label {
    display: none;
  }
  .tool-list {
    display: flex;
    flex-wrap: wrap;
    flex: 1 1 480px;
    gap: 4px;
  }
  .tool-item {
    width: auto;
    flex: 0 1 auto;
    padding: 5px 8px;
  }
  .tool-item .tool-cat,
  .tool-item .tool-code {
    display: none;
  }
  .tool-icon {
    width: 22px;
    height: 22px;
  }
}

@media (max-width: 920px) {
  .header-note {
    display: none;
  }
  .devtools-main {
    padding: 10px 12px;
  }
}

@media (max-width: 680px) {
  .devtools-sidebar {
    max-height: 40vh;
  }
  .sidebar-search {
    max-width: none;
    flex-basis: 100%;
  }
  .tool-list {
    flex-basis: 100%;
  }
  .tool-title {
    font-size: 12px;
  }
}
.devtools-shell.api-focus {
  display: block;
  padding: 0;
}
.api-focus .devtools-body,
.api-focus .devtools-main {
  display: block;
  width: 100%;
  height: 100%;
  border: 0;
  border-radius: 0;
  padding: 0;
}
.api-focus .devtools-main:not(.expanded) {
  position: relative;
}
.api-size {
  position: absolute;
  right: 6px;
  bottom: 2px;
  z-index: 2;
}
.api-focus .devtools-header,
.api-focus .devtools-sidebar {
  display: none;
}
</style>
