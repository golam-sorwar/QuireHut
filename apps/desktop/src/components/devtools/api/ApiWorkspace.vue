<script lang="ts">
/** What was chosen on the start screen. */
export type Start = { action: 'new' | 'open' | 'import' | 'example'; file?: OpenedFile };
</script>
<script setup lang="ts">
// First, so that every part can still change what it shares.
import './parts.css';
import { computed, nextTick, onBeforeUnmount, onMounted, provide, ref, shallowRef, useSlots, useTemplateRef, watch } from 'vue';
import type { ApiCheck } from '@/bindings/ApiCheck';
import type { ApiProject } from '@/bindings/ApiProject';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import StatusBar from '@/components/work/StatusBar.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import { remembered } from '@/components/work/panels';
import { asError, call, native } from '@/lib/bridge';
import { label } from '@/lib/shortcuts';
import { copyToClipboard } from '@/lib/devtools';
import { apiInput, apiLink, chooseServer, type RunInput } from '@/lib/sendTo/route';
import { refreshHistory, settings } from '@/lib/store';
import ApiConsole from './ApiConsole.vue';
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
import SaveButton from './SaveButton.vue';
import SplitLine from './SplitLine.vue';
import { checksOf, strayWords } from './checks';
import { appendRequests, type Collection } from './collection';
import { rememberMethods } from './covers';
import { away, configure, displayTarget, enabled, reach } from './dispatch';
import { exampleProject } from './example';
import { mock, start } from './mock';
import { projectFile } from './project';
import { blankProject, blankRequest, secretProblem, serializable, snippets } from './request';
import { createSending } from './sending';
import { createSession, sections, sessionKey } from './session';

const props = defineProps<{ recoverable?: boolean; start?: Start }>();
const emit = defineEmits<{ dirty: [value: boolean]; projectName: [value: string]; exit: [] }>();
const slots = useSlots();
const session = createSession();
provide(sessionKey, session);
const {
  area,
  tab,
  project,
  generation,
  log,
  credentials,
  known,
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
  addEnvironment,
  removeRequest,
  removed,
  restoreRequest,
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
  addWebhookTests,
} = session;
watch(
  () => project.value.name,
  (title) => emit('projectName', title.trim() === 'Untitled' ? '' : title.trim()),
  { immediate: true },
);
watch(dirty, (value) => emit('dirty', value));
const {
  changed,
  recovery,
  clean,
  start: begin,
  recover,
  save,
  selectFile,
} = projectFile(project, file, baseline, credentials, known, busy, failure, status, !!props.recoverable);
/** Right after a request was removed, the message line offers it back. */
const undo = computed(() => !failure.value && !!status.value && status.value === removed.value.at(-1)?.message);
type Change = 'open' | 'new' | 'import' | 'linked' | 'example';
const exchange = ref<'import' | 'guide'>();
const discard = ref<Change>();
const pendingFormat = ref('');
/** Whether a question is open. It is answered before anything is sent or saved. */
const asking = () =>
  !!exchange.value ||
  !!discard.value ||
  !!apiLink.value ||
  !!rename.value ||
  !!pendingFormat.value ||
  !!changed.value ||
  !!recovery.value;
const answer = createSending(session, asking);
/** Some fields hand over their text when they are left. A shortcut does not leave them, so they are asked for it. */
function finishField() {
  const field = document.activeElement;
  if (field instanceof HTMLInputElement && field.type !== 'checkbox' && field.type !== 'radio')
    field.dispatchEvent(new Event('change', { bubbles: true }));
}
async function saveNow(copy = false) {
  if (asking()) return;
  finishField();
  await save(copy);
}
function saveFromButton() {
  if (clean.value && !asking()) {
    failure.value = '';
    status.value = 'Nothing to save. The project has not changed.';
  } else void saveNow();
}
function sendNow() {
  if (area.value !== 'requests' || asking()) return;
  finishField();
  void send();
}
function addCheck(check: ApiCheck) {
  const list = checksOf(session.request.value);
  if (list.some((item) => item.kind === check.kind && item.field === check.field && item.value === check.value)) {
    status.value = 'This request already checks that value.';
    return;
  }
  list.push(check);
  status.value = 'Added a check to the request.';
}
const { response, previous, others, problem, cancelled, blocked, candidate, canOpenAnswer, collectPage, serverRevision } = answer;
const { send, cancel, makeRoute, openResult, sheetAnswer, protectedValues } = answer;
let incoming: Collection | undefined;
function load(data: Collection) {
  incoming = data;
  exchange.value = undefined;
  void replace('import');
}
function append(source: ApiProject) {
  if (busy.value || sending.value || running.value) return 'Wait for the current action to finish.';
  const first = project.value.requests.length;
  const issue = appendRequests(project.value, source, known.value, captures.value);
  if (issue) return issue;
  exchange.value = undefined;
  session.choose(first);
  status.value = 'Added the requests and checks. Review variables and sign-in before sending.';
  return undefined;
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
      nextHandle = '',
      notes: string[] = [];
    if (action === 'open' || target) {
      const picked = recent ?? target?.file ?? (await call('pickFiles', { many: false, kinds: ['file'], any: true }))[0];
      if (!picked) return;
      const source = (await call('apiStudio', { ask: { act: 'open', handle: picked.handle } })) as ApiProject & {
        upgraded?: boolean;
      };
      if (target && !source.requests[target.request - 1]) {
        await call('apiStudio', { ask: { act: 'closeProject', handle: picked.handle } });
        failure.value = 'This request is not in the saved project.';
        return;
      }
      const secret = secretProblem(source, [], true);
      if (secret) {
        await call('apiStudio', { ask: { act: 'closeProject', handle: picked.handle } });
        failure.value =
          (secret.unread ? secret.text : 'This project contains a secret. Remove the value from the file before opening it.') +
          (secret.place ? ' Look at ' + secret.place + '.' : '');
        return;
      }
      next = serializable(source);
      const stray = strayWords(next);
      notes = [
        source.upgraded ? 'It is from an earlier version. The first save keeps a copy of the old file beside it.' : '',
        stray ? stray + '. They are kept. See Checks.' : '',
      ].filter(Boolean);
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
    log.clear();
    selectFile(nextHandle);
    project.value = next;
    if (action === 'example') await startExample();
    baseline.value = action === 'import' ? '' : file.value;
    generation.value++;
    status.value =
      action === 'open' || target
        ? ['Project opened.', ...notes].join(' ')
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
onMounted(() =>
  begin(() => {
    const { action, file: recent } = props.start ?? {};
    if (action === 'import') exchange.value = action;
    else if (action && action !== 'new') void apply(action, recent);
  }),
);
const runInput = shallowRef<RunInput>();
watch(
  [apiInput, running],
  ([input, working]) => {
    if (!input || working) return;
    // What was sent here can be taken back until it runs.
    input.drop = () => {
      if (running.value) return false;
      if (runInput.value === input) runInput.value = undefined;
      return true;
    };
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
// Below this width the list lies over the work, as parts of the style say too.
const narrow = ref(window.innerWidth < 960);
const measure = () => (narrow.value = window.innerWidth < 960);
window.addEventListener('resize', measure);
onBeforeUnmount(() => window.removeEventListener('resize', measure));
/** Whether the list beside the slim bar can be seen. */
const listed = computed(() => (narrow.value ? sidebar.value : list.value));
const percent = () => ((below.value ? workspace.value?.clientHeight : workspace.value?.clientWidth) || 100) / 100;
const liveDestination = ref('Sends to this computer');
const destination = computed(() =>
  sending.value
    ? answer.sentTarget.value
    : area.value === 'live'
      ? liveDestination.value
      : displayTarget(ready.value.preview.address),
);
/** Said on the last line, because it holds for every request and not only for the next one. */
const reaches = computed(() => (sending.value ? destination.value : reach(destination.value, enabled.value)));
const showConsole = remembered<boolean>('api.console', false);
const consoleView = useTemplateRef<InstanceType<typeof ApiConsole>>('consoleView'),
  consoleButton = useTemplateRef<HTMLButtonElement>('consoleButton');
async function toggleConsole() {
  showConsole.value = !showConsole.value;
  await nextTick();
  if (showConsole.value) consoleView.value?.focus();
  else consoleButton.value?.focus();
}
/** Whether the last request went wrong, so that the way to the reason stands out. */
const trouble = computed(() => {
  const line = log.lines.value.at(-1);
  return !!line && (!!line.problem || (line.status ?? 0) >= 400);
});
const curl = computed(() => (ready.value.blocked ? '' : snippets(ready.value.preview).cURL));
const menus = computed(() => ({
  File: [
    { label: 'New project', run: () => replace('new') },
    { label: 'Open project', run: () => replace('open') },
    { label: 'Save project', keys: label('Mod+S'), run: () => saveNow() },
    { label: 'Export project', run: () => saveNow(true) },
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
    { label: 'Undo remove request', run: restoreRequest, disabled: !removed.value.length },
  ],
  View: [
    { label: 'Find requests', run: find },
    { label: 'Show requests', run: openList },
    { label: 'Show list', checked: listed.value, disabled: area.value === 'run', run: toggleList },
    {
      label: 'Response below the request',
      checked: below.value,
      disabled: room.value < 760,
      run: () => (preferBelow.value = !preferBelow.value),
    },
    { label: 'History', run: () => (area.value = 'history') },
    { label: 'Console', checked: showConsole.value, run: toggleConsole },
  ],
  Request: [
    { label: 'New request', run: addRequest },
    ...sections.map((name) => ({ label: name, run: () => section(name) })),
    { label: 'Variables', run: () => (area.value = 'environments') },
    { label: 'Add environment', run: addEnvironment },
  ],
  Run: [
    { label: 'Run folder', run: () => (area.value = 'run') },
    {
      label: 'Send request',
      keys: label('Mod+Enter'),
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
  <section
    class="api-studio"
    data-studio="api"
    aria-label="API project"
    @keydown.ctrl.s.exact.prevent.stop="saveNow()"
    @keydown.meta.s.exact.prevent.stop="saveNow()"
    @keydown.ctrl.enter.prevent.stop="sendNow"
    @keydown.meta.enter.prevent.stop="sendNow"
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
          :style="{ '--room': Math.max(7, project.name.length + 1) + 'ch' }"
          aria-label="Project name"
          autocomplete="off"
          placeholder="Untitled"
      /></template>
      <template #actions>
        <SaveButton v-if="area !== 'requests'" :clean="clean" @save="saveFromButton" />
        <EnvironmentPeek />
      </template>
      <template #toolbar>
        <ToolRow>
          <ToolButton v-if="area !== 'run'" name="Show list" icon="sidebar" :on="listed" @click="toggleList" />
          <ToolGroup :line="area !== 'run'">
            <ToolButton v-if="area === 'requests' && !listed" name="New request" icon="plus" @click="addRequest"
              >New request</ToolButton
            >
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
            <ToolButton v-if="area === 'requests'" name="Duplicate request" icon="copy" @click="duplicate()" />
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
      }}<button v-if="undo" type="button" class="btn quiet" aria-label="Undo remove request" @click="restoreRequest">Undo</button
      ><button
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
      <div class="area">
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
            :destination="reaches"
            :clean="clean"
            @send="send"
            @cancel="cancel"
            @save="saveFromButton"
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
              :collect="collectPage"
              :problem="problem"
              :busy="sending"
              :checks="checks"
              :add-check="addCheck"
              :curl="curl"
              :secrets="protectedValues"
            />
          </aside>
        </div>
        <EnvironmentEditor v-if="area === 'environments'" />
        <section v-if="slots.samples" v-show="area === 'samples'" class="sub" aria-label="Sample data">
          <slot name="samples" :project="project" />
        </section>
        <section v-if="slots.server" v-show="area === 'server'" class="sub" aria-label="Mock server">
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
        <ApiHistory v-if="area === 'history'" />
        <Live
          v-if="native && area === 'live'"
          :key="String(inbox)"
          :initial-inbox="inbox"
          :project="project"
          :environment="active"
          :environment-id="environmentId"
          :credentials="credentials"
          :known="known"
          @target="liveDestination = $event"
          @replay="replay"
          @tests="addWebhookTests"
        />
      </div>
    </div>
    <ApiConsole v-if="showConsole" ref="consoleView" @close="toggleConsole" />
    <StatusBar class="room">
      <span class="dot" :class="{ on: mock.port }"></span>
      <span v-if="mock.port" class="running">Mock server running</span>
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
        <button
          ref="consoleButton"
          type="button"
          class="btn quiet console-button"
          :title="trouble ? 'Console · The last request went wrong' : 'Console · The last requests of this session'"
          aria-label="Console"
          :aria-expanded="showConsole"
          @click="toggleConsole"
        >
          <AppIcon name="bullets" :size="16" /><span>Console</span><i v-if="trouble" class="trouble" />
        </button>
        <span class="local" :class="{ outside: away(destination) }" :title="reaches"
          ><AppIcon name="shield" :size="16" /><span>{{ reaches }}</span></span
        >
      </template>
    </StatusBar>
    <ExchangeDialog
      v-if="exchange"
      :project="project"
      :credentials="known"
      :environment="environment"
      :mode="exchange"
      :append="append"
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
<style scoped>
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
  gap: 8px;
  min-height: 32px;
}
.project-name {
  font-size: 16px;
  font-weight: 600;
  line-height: 24px;
  color: var(--ink);
  background: transparent;
  width: var(--room);
  min-width: 5ch;
  max-width: 70%;
  border: none;
  padding: 0;
  letter-spacing: -0.35px;
}
/* As wide as the name itself, where the system can do that. */
@supports (field-sizing: content) {
  .project-name {
    width: auto;
    field-sizing: content;
  }
}
.local {
  display: flex;
  align-items: center;
  min-width: 0;
  gap: 8px;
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
  padding: 4px 12px;
  font-size: 13px;
  color: var(--warn);
  background: var(--warn-tint);
}
.surface,
.area {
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
  display: flex;
  flex: 1;
  min-width: 0;
  min-height: 0;
}
/* The full screen button of Developer Tools lies over this corner. */
.room {
  padding-right: 44px;
}
.room :deep(.btn),
.local svg {
  flex: none;
}
.local span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
/* The way to stop the server stays in reach. Requests that leave this computer keep their words. */
@container api (max-width: 760px) {
  .running {
    display: none;
  }
  .console-button span {
    position: absolute;
    width: 1px;
    height: 1px;
    clip-path: inset(50%);
  }
}
@container api (max-width: 560px) {
  .room :deep(.facts) {
    flex-basis: 200px;
    flex-shrink: 0;
  }
  .local:not(.outside) span {
    position: absolute;
    width: 1px;
    height: 1px;
    clip-path: inset(50%);
  }
}
.console-button[aria-expanded='true'] {
  color: var(--api-ink);
  background: var(--api-soft);
}
.trouble {
  flex: none;
  width: 8px;
  height: 8px;
  background: var(--danger);
  border-radius: 50%;
}
.dot {
  flex: none;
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
.outside {
  color: var(--warn);
  font-weight: 600;
  overflow-wrap: anywhere;
}
</style>
