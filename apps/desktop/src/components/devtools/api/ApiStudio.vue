<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, provide, ref, shallowRef, useSlots, watch } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import SendTo from '@/components/work/SendTo.vue';
import StatusBar from '@/components/work/StatusBar.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import StudioScene from '@/components/work/StudioScene.vue';
import { call, native } from '@/lib/bridge';
import { copyToClipboard } from '@/lib/devtools';
import { apiInput, apiLink, chooseServer, type RunInput } from '@/lib/sendTo/route';
import { history, openReviewedTable, refreshHistory, settings } from '@/lib/store';
import ApiHistory from './ApiHistory.vue';
import ExchangeDialog from './ExchangeDialog.vue';
import FolderRun from './FolderRun.vue';
import Live from './Live.vue';
import ProjectDialogs from './ProjectDialogs.vue';
import RequestEditor from './RequestEditor.vue';
import RequestList from './RequestList.vue';
import type { Collection } from './collection';
import { projectCovers, rememberMethods } from './covers';
import { configure, displayTarget } from './dispatch';
import { mock } from './mock';
import { projectFile } from './project';
import { blankProject, projectProblem, serializable, snippets } from './request';
import { createSending } from './sending';
import { createSession, sections, sessionKey } from './session';

const props = defineProps<{ recoverable?: boolean }>();
const emit = defineEmits<{ dirty: [value: boolean]; projectName: [value: string]; exit: [] }>();
const slots = useSlots();
const modes = { requests: 'Requests', samples: 'Sample data', server: 'Mock server' } as const;
const session = createSession();
provide(sessionKey, session);
const {
  area,
  tab,
  project,
  generation,
  credentials,
  selected,
  environment,
  active,
  environmentId,
  captures,
  ready,
  status,
  failure,
  busy,
  sending,
  running,
  file,
  baseline,
  dirty,
  opened,
  hidden,
  rename,
  sidebar,
  checks,
  inbox,
  addRequest,
  removeRequest,
  duplicate,
  move,
  edit,
  find,
  folderDialog,
  section,
  show,
  livePage,
  replay,
} = session;
watch(
  () => project.value.name,
  (title) => emit('projectName', title.trim() === 'Untitled' ? '' : title.trim()),
  { immediate: true },
);
watch(dirty, (value) => emit('dirty', value));
const { changed, recovery, recover, save, selectFile } = projectFile(
  project,
  file,
  baseline,
  credentials,
  busy,
  failure,
  status,
  !!props.recoverable,
);
const landing = ref(!!props.recoverable);
const recentProjects = computed(() =>
  settings.keepRecents
    ? history.value.filter((h) => h.file && (/\.api\.json$/i.test(h.name) || projectCovers.has(h.name))).slice(0, 3)
    : [],
);
async function recentProject(file: OpenedFile) {
  if (busy.value || !landing.value) return;
  landing.value = false;
  await apply('open', file);
}
watch(
  [apiInput, apiLink, chooseServer, recovery],
  ([input, link, server, draft]) => {
    if (input || link || server || draft) landing.value = false;
  },
  { flush: 'sync', immediate: true },
);
type Change = 'open' | 'new' | 'import' | 'linked';
const exchange = ref<'import' | 'guide'>();
const discard = ref<Change>();
const pendingFormat = ref('');
const answer = createSending(
  session,
  () =>
    !!exchange.value ||
    !!discard.value ||
    !!apiLink.value ||
    !!rename.value ||
    !!pendingFormat.value ||
    !!changed.value ||
    !!recovery.value,
);
const { response, previous, problem, cancelled, blocked, candidate, table, canOpenAnswer, serverRevision } = answer;
const { send, cancel, makeRoute, openResult, sheetAnswer } = answer;
let incoming: Collection | undefined;
function load(data: Collection) {
  incoming = data;
  exchange.value = undefined;
  void replace('import');
}
async function replace(action: Change) {
  if (busy.value || sending.value || running.value) return;
  if (dirty.value || credentials.size) {
    discard.value = action;
    return;
  }
  await apply(action);
}
function stay() {
  discard.value = undefined;
  incoming = undefined;
}
async function apply(action: Change, recent?: OpenedFile) {
  const target = action === 'linked' ? apiLink.value : undefined;
  if (action === 'linked') {
    apiLink.value = undefined;
    if (!target) return;
  }
  discard.value = undefined;
  await nextTick();
  busy.value = true;
  failure.value = '';
  try {
    let next = blankProject(),
      nextHandle = '';
    if (action === 'open' || target) {
      const picked = recent ?? target?.file ?? (await call('pickFiles', { many: false, kinds: ['file'], any: true }))[0];
      if (!picked) return;
      const source = (await call('apiStudio', { ask: { act: 'open', handle: picked.handle } })) as ApiProject;
      if (target && !source.requests[target.request - 1]) {
        await call('apiStudio', { ask: { act: 'closeProject', handle: picked.handle } });
        failure.value = 'This request is not in the saved project.';
        return;
      }
      if (projectProblem(source)) {
        await call('apiStudio', { ask: { act: 'closeProject', handle: picked.handle } });
        failure.value = 'This project contains a secret. Remove the value from the file before opening it.';
        return;
      }
      next = serializable(source);
      nextHandle = picked.handle;
      if (props.recoverable && settings.keepRecents) {
        rememberMethods(picked.name, next.requests);
        void refreshHistory();
      }
    }
    if (action === 'import' && incoming) next = incoming.project;
    await call('apiStudio', { ask: { act: 'stop' } });
    await configure({ act: 'clear' });
    selected.value = target ? target.request - 1 : 0;
    environment.value = 0;
    tab.value = 'Query';
    area.value = 'requests';
    credentials.clear();
    opened.value = [selected.value];
    hidden.value.clear();
    captures.value.clear();

    answer.reset();
    selectFile(nextHandle);
    project.value = next;
    baseline.value = action === 'import' ? '' : file.value;
    generation.value++;
    status.value =
      action === 'open' || target
        ? 'Project opened.'
        : action === 'import'
          ? 'Imported ' +
            next.requests.length +
            ' requests · ' +
            incoming?.skippedScripts +
            ' script lines skipped · ' +
            incoming?.omitted +
            ' sign-in values omitted.'
          : 'New project ready.';
    incoming = undefined;
  } catch {
    failure.value = 'Could not open this project. Check the file and try again.';
  } finally {
    busy.value = false;
  }
}
const runInput = shallowRef<RunInput>();
watch(
  [apiInput, running],
  ([input, working]) => {
    if (!input || working) return;
    runInput.value = input;
    apiInput.value = undefined;
    area.value = 'run';
  },
  { immediate: true },
);
watch(chooseServer, (show) => {
  if (show) {
    area.value = 'server';
    chooseServer.value = false;
  }
});
watch(project, () => {
  runInput.value = undefined;
});
async function copyServer() {
  if (mock.port)
    status.value = (await copyToClipboard('http://127.0.0.1:' + mock.port, true)).ok
      ? 'Copied server address.'
      : 'Select the address to copy it.';
}
const split = ref(50),
  workspace = ref<HTMLElement>();
function resize(value: number) {
  split.value = Math.max(36, Math.min(64, value));
}
function resizeByPointer(event: PointerEvent) {
  if (!(event.currentTarget as HTMLElement).hasPointerCapture(event.pointerId)) return;
  const rect = workspace.value!.getBoundingClientRect();
  resize((100 * (event.clientX - rect.left)) / rect.width);
}
const liveDestination = ref('Sends to this computer');
const destination = computed(() =>
  sending.value
    ? answer.sentTarget.value
    : area.value === 'live'
      ? liveDestination.value
      : displayTarget(ready.value.preview.address),
);
const curl = computed(() => (ready.value.blocked ? '' : snippets(ready.value.preview).cURL));
const menus = computed(() => ({
  File: [
    { label: 'New project', run: () => replace('new') },
    { label: 'Open project', run: () => replace('open') },
    { label: 'Save project', run: () => save(false) },
    { label: 'Export project', run: () => save(true) },
    { label: 'Import requests', run: () => (exchange.value = 'import') },
    { label: 'Back to Developer Tools', run: () => emit('exit') },
  ],
  Edit: [
    { label: 'Rename request', run: edit },
    { label: 'New folder', run: () => folderDialog() },
    { label: 'Duplicate request', run: () => duplicate() },
    { label: 'Move request up', run: () => move(-1), disabled: !selected.value },
    { label: 'Move request down', run: () => move(1), disabled: selected.value === project.value.requests.length - 1 },
    { label: 'Remove request', run: removeRequest, disabled: project.value.requests.length < 2 },
  ],
  View: [
    { label: 'Find requests', run: find },
    {
      label: 'Show requests',
      run: () => {
        area.value = 'requests';
        sidebar.value = true;
      },
    },
    { label: 'History', run: () => (area.value = 'history') },
  ],
  Request: [{ label: 'New request', run: addRequest }, ...sections.map((name) => ({ label: name, run: () => section(name) }))],
  Run: [
    { label: 'Run folder', run: () => (area.value = 'run') },
    {
      label: 'Send request',
      run: send,
      disabled: area.value !== 'requests' || !!ready.value.missing.length || !!ready.value.problems.length,
    },
  ],
  Data: [
    ...(native
      ? [
          { label: 'Live', run: () => livePage() },
          { label: 'Webhook inbox', run: () => livePage(true) },
        ]
      : []),
    ...(candidate.value ? [{ label: 'Create mock route', run: makeRoute }] : []),
    { label: 'Sample data', run: () => (area.value = 'samples') },
    { label: 'Mock server', run: () => (area.value = 'server') },
  ],
  Tools: [
    { label: 'API guide', run: () => (exchange.value = 'guide') },
    { label: 'Copy as code', run: () => section('Code') },
  ],
}));
onBeforeUnmount(() => {
  void cancel();
  answer.reset();
  void configure({ act: 'clear' }).catch(() => {});
  credentials.clear();
  void call('apiStudio', { ask: { act: 'stop' } }).catch(() => {});
});
</script>

<template>
  <StudioScene
    v-if="landing"
    kind="api"
    :actions="[
      { label: 'New project', run: () => (landing = false) },
      {
        label: 'Open project',
        run: () => {
          landing = false;
          void replace('open');
        },
      },
      {
        label: 'Import',
        run: () => {
          landing = false;
          exchange = 'import';
        },
      },
    ]"
  >
    <div v-if="recentProjects.length" class="recent-projects">
      <button v-for="h in recentProjects" :key="h.id" type="button" class="clip" :title="h.name" @click="recentProject(h.file!)">
        <span class="methods" aria-hidden="true"
          ><span v-for="(verb, i) of projectCovers.get(h.name)" :key="i">{{ verb }}</span></span
        >{{ h.name }}
      </button>
    </div>
  </StudioScene>
  <section
    v-else
    class="api-studio"
    data-studio="api"
    aria-label="API project"
    @keydown.ctrl.enter.prevent.stop="area === 'requests' && !exchange && !discard && !rename && send()"
    @keydown.meta.enter.prevent.stop="area === 'requests' && !exchange && !discard && !rename && send()"
  >
    <StudioHeader
      kind="api"
      :name="project.name || 'API Studio'"
      :state="
        (dirty ? 'Unsaved changes' : 'Project ready') +
        ' · ' +
        project.requests.length +
        ' ' +
        (project.requests.length === 1 ? 'request' : 'requests')
      "
      :menus="menus"
      :inert="running"
    >
      <template #name
        ><input
          class="project-name"
          v-model="project.name"
          :style="{ width: Math.max(7, project.name.length + 1) + 'ch' }"
          aria-label="Project name"
          autocomplete="off"
          placeholder="Untitled"
      /></template>
      <template #actions>
        <button
          class="btn quiet"
          type="button"
          aria-label="New project"
          title="New project"
          :disabled="busy"
          @click="replace('new')"
        >
          <AppIcon name="page" :size="17" /><span class="sr">New project</span>
        </button>
        <button
          class="btn quiet"
          type="button"
          aria-label="Open project"
          title="Open project"
          :disabled="busy"
          @click="replace('open')"
        >
          <AppIcon name="open" :size="17" /><span class="sr">Open project</span>
        </button>
        <button
          class="btn quiet"
          type="button"
          aria-label="Save project"
          title="Save project"
          :disabled="busy"
          @click="save(false)"
        >
          <AppIcon name="save" :size="17" /><span class="long">Save project</span>
        </button>
        <button class="btn" type="button" aria-label="Export project" title="Export project" :disabled="busy" @click="save(true)">
          <AppIcon name="extract" :size="17" /><span>Export<span class="sr"> project</span></span>
        </button>
        <button class="btn" type="button" @click="addRequest"><AppIcon name="plus" :size="16" />New request</button>
      </template>
      <template #toolbar>
        <button
          class="btn quiet narrow"
          type="button"
          aria-label="Show request list"
          title="Show request list"
          @click="sidebar = !sidebar"
        >
          <AppIcon name="sidebar" :size="16" />
        </button>
        <label class="inline"
          ><span class="long">Environment</span>
          <select v-model="environment" class="select" aria-label="Environment">
            <option v-for="(item, index) in project.environments" :key="index" :value="index">
              {{ item.name || 'Untitled' }}
            </option>
          </select>
        </label>
        <button
          class="btn quiet"
          type="button"
          aria-label="Variables"
          title="Variables"
          :aria-pressed="area === 'requests' && tab === 'Variables'"
          @click="section('Variables')"
        >
          <AppIcon name="braces" :size="16" /><span class="sr">Variables</span>
        </button>
        <div class="separator"></div>
        <button type="button" class="btn quiet" :aria-pressed="area === 'run'" @click="area = 'run'">
          <AppIcon name="play" :size="16" />Run folder
        </button>
        <button title="Checks" aria-label="Checks" type="button" class="btn quiet" @click="section('Checks')">
          <AppIcon name="checklist" :size="16" /><span class="long">Checks</span>
        </button>
        <div class="areas" role="tablist" aria-label="Project tools">
          <button
            v-for="(label, id) of modes"
            :key="id"
            class="btn quiet"
            type="button"
            role="tab"
            :aria-selected="area === id"
            :aria-pressed="area === id"
            @click="show(id)"
          >
            <AppIcon :name="id === 'requests' ? 'code' : id === 'samples' ? 'table' : 'desktop'" :size="16" />{{ label }}
          </button>
        </div>
        <div class="separator"></div>
        <button
          v-if="native"
          type="button"
          class="btn quiet"
          title="Live"
          aria-label="Live"
          :aria-pressed="area === 'live'"
          @click="livePage()"
        >
          <AppIcon name="link" :size="16" /><span class="long">Live</span>
        </button>
        <button title="Import" aria-label="Import" class="btn quiet" type="button" @click="exchange = 'import'">
          <AppIcon name="open" :size="16" /><span class="long">Import</span>
        </button>
        <button title="Copy as code" aria-label="Copy as code" class="btn quiet" type="button" @click="section('Code')">
          <AppIcon name="code" :size="16" /><span class="long">Copy as code</span>
        </button>
        <button title="API guide" aria-label="API guide" class="btn quiet" type="button" @click="exchange = 'guide'">
          <AppIcon name="book" :size="16" /><span class="long">API guide</span>
        </button>
        <SendTo
          v-if="table || canOpenAnswer"
          title="API response"
          :records="table ? () => table! : undefined"
          :open-sheet="!table && canOpenAnswer ? sheetAnswer : undefined"
        />
        <button
          title="Open as table"
          aria-label="Open as table"
          class="btn quiet"
          type="button"
          v-if="table"
          @click="openReviewedTable(table, undefined, true)"
        >
          <AppIcon name="table" :size="16" /><span class="long">Open as table</span>
        </button>
        <button title="Find requests" class="btn quiet" type="button" aria-label="Find requests" @click="find">
          <AppIcon name="search" :size="16" /><span class="long">Find</span>
        </button>
        <button title="History" aria-label="History" class="btn quiet" type="button" @click="area = 'history'">
          <AppIcon name="history" :size="16" /><span class="long">History</span>
        </button>
      </template>
    </StudioHeader>
    <div v-if="failure || status" class="message line" :class="{ problem: failure }" :role="failure ? 'alert' : 'status'">
      {{ failure || status
      }}<button
        type="button"
        class="btn quiet"
        aria-label="Dismiss message"
        @click="
          failure = '';
          status = '';
        "
      >
        <AppIcon name="close" :size="15" />
      </button>
    </div>
    <div :key="generation" class="surface">
      <RequestList v-if="area !== 'run'" />
      <div v-show="area === 'requests'" class="workspace" ref="workspace" :style="{ '--split': split + '%' }">
        <RequestEditor
          v-model:format="pendingFormat"
          :blocked="blocked"
          :cancelled="cancelled"
          :destination="destination"
          @send="send"
          @cancel="cancel"
        />
        <div
          class="divider"
          role="separator"
          aria-label="Request width"
          tabindex="0"
          aria-orientation="vertical"
          aria-valuemin="36"
          aria-valuemax="64"
          :aria-valuenow="Math.round(split)"
          @pointerdown="($event.currentTarget as HTMLElement).setPointerCapture($event.pointerId)"
          @pointermove="resizeByPointer"
          @keydown.left.prevent="resize(split - 2)"
          @keydown.right.prevent="resize(split + 2)"
          @dblclick="split = 50"
        ></div>
        <aside class="result" :class="{ withTabs: opened.length > 1 }" aria-label="Send and check">
          <slot
            name="send"
            :create-mock="candidate ? makeRoute : undefined"
            :key="selected"
            :response="response"
            :environment="environmentId"
            :previous="previous"
            :problem="problem"
            :busy="sending"
            :checks="checks"
            :curl="curl"
          />
        </aside>
      </div>
      <section v-if="slots.samples" v-show="area === 'samples'" class="sub scroll" aria-label="Sample data">
        <slot name="samples" :project="project" />
      </section>
      <section v-if="slots.server" v-show="area === 'server'" class="sub scroll" aria-label="Mock server">
        <slot name="server" :key="serverRevision" :project="project" />
      </section>
      <FolderRun
        v-if="area === 'run'"
        :input="runInput"
        :project="project"
        :selected="selected"
        :environment="environment"
        :environment-id="environmentId"
        :secrets="credentials"
        @running="running = $event"
        @open="openResult"
      />
      <ApiHistory v-if="area === 'history'" class="sub scroll" />
      <Live
        v-if="native && area === 'live'"
        :key="String(inbox)"
        :initial-inbox="inbox"
        :environment="active"
        :environment-id="environmentId"
        :credentials="credentials"
        @target="liveDestination = $event"
        @replay="replay"
      />
    </div>
    <StatusBar class="room">
      <span class="dot" :class="{ on: mock.port }"></span>
      <span v-if="mock.port">Mock server running</span>
      <slot name="serverStatus" :key="generation" :project="project" />
      <button
        v-if="mock.port"
        type="button"
        class="btn quiet"
        title="Copy server address"
        aria-label="Copy server address"
        @click="copyServer"
      >
        <AppIcon name="copy" :size="15" />
      </button>
      <template #right>
        <span class="local" :class="{ outside: destination !== 'Sends to this computer' }"
          ><AppIcon name="shield" :size="16" />{{ destination }}</span
        >
      </template>
    </StatusBar>
    <ExchangeDialog
      v-if="exchange"
      :project="project"
      :credentials="credentials"
      :environment="environment"
      :mode="exchange"
      @close="exchange = undefined"
      @import="load"
    />
    <ProjectDialogs
      :recovery="recovery"
      :changed="changed"
      :discard="!!discard"
      @linked="replace('linked')"
      @recover="recover"
      @forget="selectFile()"
      @copy="save(false, true)"
      @keep="changed = false"
      @discard="discard && apply(discard)"
      @stay="stay"
    />
  </section>
</template>
<style scoped src="./parts.css"></style>
<style scoped>
.recent-projects {
  display: flex;
  gap: 12px;
  margin-top: 18px;
}
.recent-projects button {
  border: 1px solid #ffffff50;
  background: #ffffff14;
  font-size: 12px;
  text-align: left;
  max-width: 31%;
  padding: 10px;
  border-radius: 10px;
  color: white;
  cursor: pointer;
}
.methods {
  display: grid;
  font-size: 10px;
  line-height: 1.55;
  gap: 2px;
  min-width: 100px;
}
.methods:not(:empty) {
  margin-bottom: 5px;
}
.methods span {
  display: flex;
  align-items: center;
  gap: 8px;
}
.methods span:after {
  content: '';
  flex: 1;
  background: #ffffff90;
  height: 3px;
  border-radius: 3px;
}
.api-studio {
  --mono: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  --api-ink: #42289c;
  --api-soft: #efeafd;
  --api-accent: #7352db;
  --api-blue: #174ab5;
  container: api / inline-size;
  height: 100%;
  min-height: 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  color: var(--ink);
  background: var(--panel);
  font-size: 13px;
  overflow-wrap: anywhere;
}
[data-theme='dark'] .api-studio {
  --api-ink: #d3c4ff;
  --api-soft: #392e57;
  --api-accent: #ba9cff;
  --api-blue: #99bbff;
}
[data-theme='contrast'] .api-studio {
  --api-ink: var(--ink);
  --api-soft: var(--tint);
  --api-accent: var(--ink);
  --api-blue: var(--ink);
}
.api-studio .btn {
  font-size: 13px;
  gap: 6px;
  min-height: 32px;
}
.project-name {
  font-size: 17px;
  font-weight: 600;
  line-height: 24px;
  color: var(--ink);
  background: transparent;
  min-width: 5ch;
  max-width: 70%;
  border: none;
  padding: 0;
  letter-spacing: -0.35px;
}
.areas,
.local {
  display: flex;
  align-items: center;
  min-width: 0;
  gap: 8px;
}
.areas {
  gap: 2px;
  flex: none;
}
.api-studio :deep(.commands) .inline {
  flex: none;
  padding-left: 4px;
  gap: 4px;
}
.api-studio :deep(.commands) .select {
  width: auto;
  max-width: 130px;
  padding: 4px 26px 4px 3px;
  border-color: transparent;
  background-color: transparent;
  font-size: 13px;
}
.api-studio :deep(.commands) .btn {
  padding-inline: 9px;
}
.api-studio :deep(.main-actions) .quiet {
  padding-inline: 6px;
}
.message {
  background: var(--sunken);
  justify-content: space-between;
  padding: 0 12px;
}
.problem,
.api-studio :deep(.problem) {
  padding: 6px 12px;
  font-size: 13px;
  color: var(--warn);
  background: var(--warn-tint);
}
.surface {
  display: flex;
  position: relative;
  flex: 1;
  min-height: 0;
  min-width: 0;
}
.workspace {
  flex: 1;
  min-width: 0;
  display: grid;
  grid-template-columns: minmax(0, calc(var(--split) - 1px)) 1px minmax(0, 1fr);
  grid-template-rows: minmax(0, 1fr);
}
.result {
  min-width: 0;
  min-height: 0;
}
.divider {
  position: relative;
  background: var(--line);
  cursor: col-resize;
  touch-action: none;
  z-index: 1;
}
.divider:after {
  content: '';
  position: absolute;
  inset: 0 -4px;
}
.divider:hover,
.divider:focus-visible {
  background: var(--api-accent);
}
@media (min-width: 1100px) {
  .result.withTabs {
    padding-top: 33px;
  }
  .result.withTabs:before {
    display: block;
    content: '';
    border-bottom: 1px solid var(--line);
    margin-top: -1px;
  }
}

.sub {
  padding: 16px;
  flex: 1;
  min-width: 0;
}
/* The full screen button of Developer Tools lies over this corner. */
.room {
  padding-right: 44px;
}
.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--muted);
}
.dot.on {
  background: var(--action);
  box-shadow: 0 0 0 4px var(--tint);
}
.local {
  margin-left: auto;
}
.api-studio .narrow {
  display: none;
}
@media (max-width: 1099px) {
  .workspace {
    display: flex;
    flex-direction: column;
    overflow: auto;
  }
  .divider {
    display: none;
  }
  .result {
    border-top: 1px solid var(--line);
    min-height: 402px;
    flex: 1;
  }
  .long {
    display: none;
  }
  .api-studio :deep(.commands) .btn {
    padding-inline: 6px;
  }
  .api-studio :deep(.main-actions) .btn {
    padding-inline: 6px;
  }
}
@media (min-width: 1100px) and (max-width: 1399px) {
  .api-studio :deep(.commands) .long {
    display: none;
  }
}
@media (min-width: 1400px) and (max-width: 1559px) {
  .api-studio :deep(.commands) .btn {
    padding-inline: 5px;
  }
  .api-studio :deep(.commands) [aria-label='History'] .long,
  .api-studio :deep(.commands) [aria-label='Find requests'] .long {
    display: none;
  }
}
@media (max-width: 959px) {
  .areas :deep(svg) {
    display: none;
  }
  .api-studio :deep(.commands) {
    gap: 2px;
  }
}
.outside {
  color: var(--warn);
  font-weight: 600;
  max-width: 60%;
  overflow-wrap: anywhere;
}
</style>
