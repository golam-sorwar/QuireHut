<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, provide, ref, shallowRef, useSlots, useTemplateRef, watch } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import StatusBar from '@/components/work/StatusBar.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import StudioScene from '@/components/work/StudioScene.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import { remembered } from '@/components/work/panels';
import { asError, call, native } from '@/lib/bridge';
import { label } from '@/lib/shortcuts';
import { copyToClipboard } from '@/lib/devtools';
import { apiInput, apiLink, chooseServer, type RunInput } from '@/lib/sendTo/route';
import { history, refreshHistory, settings } from '@/lib/store';
import ApiHistory from './ApiHistory.vue';
import ExchangeDialog from './ExchangeDialog.vue';
import EnvironmentEditor from './EnvironmentEditor.vue';
import EnvironmentPeek from './EnvironmentPeek.vue';
import FolderRun from './FolderRun.vue';
import Live from './Live.vue';
import ProjectDialogs from './ProjectDialogs.vue';
import RequestEditor from './RequestEditor.vue';
import ProjectBar from './ProjectBar.vue';
import RequestList from './RequestList.vue';
import SplitLine from './SplitLine.vue';
import type { Collection } from './collection';
import { projectCovers, rememberMethods } from './covers';
import { configure, displayTarget } from './dispatch';
import { exampleProject } from './example';
import { mock, start } from './mock';
import { projectFile } from './project';
import { blankProject, blankRequest, secretProblem, serializable, snippets } from './request';
import { createSending } from './sending';
import { createSession, sections, sessionKey } from './session';

const props = defineProps<{ recoverable?: boolean }>();
const emit = defineEmits<{ dirty: [value: boolean]; projectName: [value: string]; exit: [] }>();
const slots = useSlots();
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
  list,
  checks,
  inbox,
  addRequest,
  removeRequest,
  duplicate,
  move,
  edit,
  find,
  openList,
  toggleList,
  folderDialog,
  section,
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
type Change = 'open' | 'new' | 'import' | 'linked' | 'example';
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
const { response, previous, others, problem, cancelled, blocked, candidate, canOpenAnswer, serverRevision } = answer;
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
async function startExample() {
  await start(project.value, 0);
  if (mock.port) active.value.variables = [{ kind: 'plain', name: 'base', value: 'http://127.0.0.1:' + mock.port }];
}
/** Offered while the project is still empty, so that nothing is replaced. */
const untouched = computed(
  () => !dirty.value && project.value.requests.length === 1 && project.value.requests[0]!.address === blankRequest().address,
);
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
      const secret = secretProblem(source);
      if (secret) {
        await call('apiStudio', { ask: { act: 'closeProject', handle: picked.handle } });
        failure.value =
          'This project contains a secret. Remove the value from the file before opening it.' +
          (secret.place ? ' Look at ' + secret.place + '.' : '');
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
    if (action === 'example') next = exampleProject();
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
    if (action === 'example') await startExample();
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
          : action === 'example'
            ? 'The example answers on this computer. Press Send to try it.'
            : 'New project ready.';
    if (action === 'example' && !mock.port) failure.value = 'Could not start the mock server. Open Mock server and try again.';
    incoming = undefined;
  } catch (e) {
    // The reader says which line or field is wrong. It never quotes the file.
    const error = asError(e);
    failure.value =
      'Could not open this project. ' + (error.code === 'invalidRequest' ? error.detail : 'Check the file and try again.');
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
// The answer sits beside the request, or below it when a person prefers that or there is too little room.
const across = remembered<number>('api.split', 50),
  down = remembered<number>('api.splitBelow', 42),
  preferBelow = remembered<boolean>('api.below', false),
  room = ref(1280);
const workspace = useTemplateRef<HTMLElement>('workspace');
const below = computed(() => preferBelow.value || room.value < 760);
// Until something was sent there is no answer to make room for.
const idle = computed(() => below.value && !response.value && !problem.value && !sending.value);
const split = computed({
  get: () => (below.value ? down.value : across.value),
  set: (to: number) => ((below.value ? down : across).value = to),
});
// In a very low window the answer starts below the edge. Bring it up when it arrives.
watch(response, async (reply) => {
  if (!reply || !below.value) return;
  await nextTick();
  if (workspace.value) workspace.value.scrollTop = workspace.value.scrollHeight;
});
let watcher: ResizeObserver | undefined;
watch(
  workspace,
  (el) => {
    watcher?.disconnect();
    if (!el || typeof ResizeObserver === 'undefined') return;
    watcher = new ResizeObserver(() => {
      if (el.clientWidth) room.value = el.clientWidth;
    });
    watcher.observe(el);
  },
  { flush: 'post' },
);
onBeforeUnmount(() => watcher?.disconnect());
const percent = () => ((below.value ? workspace.value?.clientHeight : workspace.value?.clientWidth) || 100) / 100;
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
    { label: 'Try an example', run: () => replace('example') },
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
    { label: 'Show requests', run: openList },
    {
      label: 'Response below the request',
      checked: below.value,
      disabled: room.value < 760,
      run: () => (preferBelow.value = !preferBelow.value),
    },
    { label: 'History', run: () => (area.value = 'history') },
  ],
  Request: [
    { label: 'New request', run: addRequest },
    ...sections.map((name) => ({ label: name, run: () => section(name) })),
    { label: 'Variables', run: () => (area.value = 'environments') },
  ],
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
      {
        label: 'Try an example',
        run: () => {
          landing = false;
          void replace('example');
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
    @keydown.ctrl.s.exact.prevent.stop="!exchange && !discard && !rename && save(false)"
    @keydown.meta.s.exact.prevent.stop="!exchange && !discard && !rename && save(false)"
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
          :title="'Save project · ' + label('Mod+S')"
          :disabled="busy"
          @click="save(false)"
        >
          <AppIcon name="save" :size="17" /><span class="long">Save project</span>
        </button>
        <button class="btn" type="button" aria-label="Export project" title="Export project" :disabled="busy" @click="save(true)">
          <AppIcon name="extract" :size="17" /><span class="long">Export<span class="sr"> project</span></span>
        </button>
        <EnvironmentPeek />
      </template>
      <template #toolbar>
        <ToolRow>
          <ToolButton
            v-if="area === 'requests'"
            name="Show request list"
            icon="sidebar"
            :on="sidebar || list"
            @click="toggleList"
          />
          <ToolGroup :line="area === 'requests'">
            <ToolButton name="New request" icon="plus" @click="addRequest">New request</ToolButton>
            <ToolButton name="Import" hint="Import requests" icon="import" @click="exchange = 'import'">Import</ToolButton>
          </ToolGroup>
          <ToolGroup>
            <ToolButton
              name="Run folder"
              hint="Send a folder of requests in order"
              icon="play"
              :on="area === 'run'"
              @click="area = 'run'"
              >Run folder</ToolButton
            >
          </ToolGroup>
          <ToolGroup :rank="1">
            <ToolButton name="Find requests" icon="search" @click="find" />
            <ToolButton name="Duplicate request" icon="copy" @click="duplicate()" />
            <ToolButton name="API guide" hint="Write a guide to these requests" icon="book" @click="exchange = 'guide'" />
          </ToolGroup>
          <span class="grow" />
          <ToolGroup v-if="area === 'requests' && room >= 760" :line="false" :rank="2">
            <ToolButton
              name="Response below"
              hint="Response below the request"
              icon="sidebar"
              class="bottom"
              :on="below"
              @click="preferBelow = !preferBelow"
            />
          </ToolGroup>
        </ToolRow>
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
      <ProjectBar :inert="running" />
      <RequestList v-if="area === 'requests'" />
      <div
        v-show="area === 'requests'"
        class="workspace"
        :class="{ below, idle }"
        ref="workspace"
        :style="{ '--split': split + '%' }"
      >
        <RequestEditor
          v-model:format="pendingFormat"
          :blocked="blocked"
          :cancelled="cancelled"
          :destination="destination"
          @send="send"
          @cancel="cancel"
        />
        <SplitLine
          v-if="!idle"
          v-model="split"
          :label="below ? 'Request height' : 'Request width'"
          :flat="below"
          :least="25"
          :most="75"
          :start="below ? 42 : 50"
          :unit="percent"
        />
        <aside class="result" aria-label="Send and check">
          <slot
            name="send"
            :try-example="untouched ? () => replace('example') : undefined"
            :create-mock="candidate ? makeRoute : undefined"
            :open-sheet="canOpenAnswer ? sheetAnswer : undefined"
            :key="selected"
            :response="response"
            :environment="environmentId"
            :previous="previous"
            :others="others"
            :problem="problem"
            :busy="sending"
            :checks="checks"
            :curl="curl"
          />
        </aside>
      </div>
      <EnvironmentEditor v-if="area === 'environments'" />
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
.local {
  display: flex;
  align-items: center;
  min-width: 0;
  gap: 8px;
}
.api-studio :deep(.main-actions) .quiet {
  padding-inline: 6px;
}
/* The sidebar icon on its side: a part at the bottom. */
.bottom :deep(svg) {
  rotate: -90deg;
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
/* In a very low window both parts keep a useful height and the two scroll together. */
.workspace.below {
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: minmax(164px, calc(var(--split) - 1px)) 1px minmax(236px, 1fr);
  overflow-y: auto;
}
.workspace.idle {
  grid-template-rows: minmax(164px, 1fr) 128px;
}
.idle .result {
  border-top: 1px solid var(--line);
}
.result {
  min-width: 0;
  min-height: 0;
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
@media (max-width: 1099px) {
  .long {
    display: none;
  }
}
.outside {
  color: var(--warn);
  font-weight: 600;
  overflow-wrap: anywhere;
}
</style>
