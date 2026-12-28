<script setup lang="ts">
import SendTo from '@/components/work/SendTo.vue';
import { computed, nextTick, onBeforeUnmount, reactive, ref, shallowRef, useSlots, useTemplateRef, watch } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import AppIcon from '@/components/AppIcon.vue';
import StudioScene from '@/components/work/StudioScene.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { ApiUpload } from '@/bindings/ApiUpload';
import BodyEditor from './BodyEditor.vue';
import ApiAccess from './ApiAccess.vue';
import { configure, sendApi, cancelApi, displayTarget } from './dispatch';
import type { MenuEntry } from '@/components/work/action';
import { label } from '@/lib/shortcuts';
import ContextMenu from '@/components/work/ContextMenu.vue';
import StatusBar from '@/components/work/StatusBar.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import type { ApiRequest } from '@/bindings/ApiRequest';
import { native, asError } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { mock, refresh, routeFromAnswer } from './mock';
import { checkedReply, evaluate, withCaptured, type Reply } from './checks';
import { rearrange, releaseReply } from './runner';
import type { Collection } from './collection';
import ExchangeDialog from './ExchangeDialog.vue';
import ApiHistory from './ApiHistory.vue';
import Live from './Live.vue';
import SignIn from './SignIn.vue';
import CheckEditor from './CheckEditor.vue';
import FolderRun from './FolderRun.vue';
import { call } from '@/lib/bridge';
import { copyToClipboard } from '@/lib/devtools';
import { projectFile } from './project';
import { assignFolder, treeRows, relocate, duplicateRequest, type TreeRow } from './tree';
import { asTable } from './response';
import { readReply } from './checks';
import { openReviewedTable, history, settings, refreshHistory } from '@/lib/store';
import { projectCovers, rememberMethods } from './covers';
import { apiLink, apiInput, chooseServer, type RunInput } from '@/lib/sendTo/route';
import type { OpenedFile } from '@/bindings/OpenedFile';
import FieldList from './FieldList.vue';
import {
  blankProject,
  blankRequest,
  readyRequest,
  projectProblem,
  languages,
  methods,
  prepare,
  serializable,
  snippets,
  type Language,
  type Secrets,
} from './request';

const props = defineProps<{ recoverable?: boolean }>();
const emit = defineEmits<{ dirty: [value: boolean]; projectName: [value: string]; exit: [] }>();
const slots = useSlots();
type Area = 'requests' | 'samples' | 'server' | 'run' | 'history' | 'live';
const modes = { requests: 'Requests', samples: 'Sample data', server: 'Mock server' } as const;
const area = ref<Area>('requests');
const tabs = ['Query', 'Headers', 'Body', 'Sign-in', 'Before and after', 'Checks', 'Variables', 'Code'] as const;
const tab = ref<(typeof tabs)[number]>('Query');
const language = ref<Language>('cURL');
const project = ref(blankProject());
watch(
  () => project.value.name,
  (title) => emit('projectName', title.trim() === 'Untitled' ? '' : title.trim()),
  { immediate: true },
);
const generation = ref(0);
const credentials: Secrets = reactive(new Map());
const selected = ref(0),
  environment = ref(0);
const request = computed(() => project.value.requests[selected.value]!);
const active = computed(() => project.value.environments[environment.value]!);
// Use a fresh scope per environment object, even across imports with identical names.
const sessions = new WeakMap<object, string>();
const environmentId = computed(() => {
  const key = active.value;
  if (!sessions.has(key)) sessions.set(key, crypto.randomUUID());
  return sessions.get(key)!;
});
const attachments = new WeakMap<object, ApiUpload[]>();
const uploads = computed(() => {
  const key = request.value;
  if (!attachments.has(key)) attachments.set(key, reactive<ApiUpload[]>([]));
  return attachments.get(key)!;
});
const pendingFormat = ref('');
function changeFormat(event: Event) {
  const input = event.target as HTMLSelectElement;
  const target = input.value;
  input.value = request.value.format;
  const table = (kind: string) => ['file', 'multipart', 'form'].includes(kind);
  if (
    (table(target) || table(input.value) || input.value === 'graphql') &&
    (request.value.body || request.value.fields?.length || request.value.variables || uploads.value.length)
  ) {
    pendingFormat.value = target;
    return;
  }
  request.value.format = target;
}
function replaceBody() {
  for (const f of request.value.fields ?? []) credentials.delete(f);
  request.value.fields = undefined;
  request.value.variables = undefined;
  request.value.body = '';
  uploads.value.splice(0);
  request.value.format = pendingFormat.value;
  pendingFormat.value = '';
}
const captures = ref(new Map<number, Map<string, string>>());
const ready = computed(() =>
  prepare(
    readyRequest(project.value, selected.value),
    withCaptured(active.value, captures.value.get(environment.value) ?? new Map()),
    credentials,
  ),
);
const examples = computed(() => snippets(ready.value.preview));
const canCopy = computed(() => !ready.value.blocked);
const status = ref(''),
  failure = ref(''),
  busy = ref(false);
const file = computed(() => JSON.stringify(serializable(project.value)));
const baseline = ref(file.value);
const dirty = computed(() => file.value !== baseline.value);
watch(dirty, (value) => emit('dirty', value));
watch(
  file,
  () => {
    status.value = '';
    failure.value = '';
  },
  { flush: 'sync' },
);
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
let incoming: Collection | undefined;
function load(data: Collection) {
  incoming = data;
  exchange.value = undefined;
  void replace('import');
}
const discard = ref<Change>();
const title = ref<HTMLInputElement>();
async function replace(action: Change) {
  if (busy.value || sending.value || running.value) return;
  if (dirty.value || credentials.size) {
    discard.value = action;
    return;
  }
  await apply(action);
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

    resetReply();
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
async function addRequest() {
  project.value.requests.push(blankRequest());
  const index = project.value.requests.length - 1;
  if (project.value.folders) assignFolder(project.value, index, folder.value);
  choose(index);
  sidebar.value = true;
  editing.value = true;
  tab.value = 'Query';
  await nextTick();
  title.value?.select();
}
function removeRequest() {
  if (project.value.requests.length < 2) return;
  for (const field of [...request.value.headers, ...request.value.query, ...(request.value.fields ?? [])])
    credentials.delete(field);
  const old = selected.value;

  opened.value = opened.value.filter((i) => i !== old).map((i) => (i > old ? i - 1 : i));
  selected.value = Math.max(0, old - 1);
  resetReply();
  rearrange(project.value, old);
  choose(selected.value);
}
function addEnvironment() {
  const list = project.value.environments;
  list.push({ name: 'Environment ' + (list.length + 1), variables: [] });
  environment.value = list.length - 1;
  tab.value = 'Variables';
}
function removeEnvironment() {
  if (project.value.environments.length < 2) return;
  for (const field of active.value.variables) credentials.delete(field);
  const old = environment.value;
  environment.value = Math.max(0, old - 1);
  project.value.environments.splice(old, 1);
  captures.value.clear();
}
function useServer() {
  request.value.address = 'http://127.0.0.1:' + mock.port + (project.value.routes.find((r) => r.method === 'GET')?.path ?? '/');
}
async function copyCode() {
  const result = await copyToClipboard(examples.value[language.value], true);
  status.value = result.ok
    ? 'Copied ' + language.value + ' without secret values.'
    : 'Clipboard unavailable. Select the code and copy it.';
}
const sending = ref(false),
  running = ref(false),
  sendProblem = ref(''),
  response = shallowRef<Reply | null>(null),
  previous = shallowRef<Reply | null>(null);
const liveDestination = ref('Sends to this computer'),
  inbox = ref(false),
  serverRevision = ref(0);
const sentRequest = shallowRef<ApiRequest>();
const candidate = computed(() =>
  response.value && sentRequest.value ? routeFromAnswer(sentRequest.value, response.value) : null,
);
function makeRoute() {
  if (mock.port || mock.busy) {
    failure.value = 'Stop the mock server before changing its routes.';
    return;
  }
  const route = candidate.value;
  if (!route) {
    failure.value = 'Couldn’t create a route. Choose a complete text answer without credentials.';
    return;
  }
  if (project.value.routes.length >= 200) {
    failure.value = 'Remove a route before adding more. A server can have up to 200 routes.';
    return;
  }
  if (projectProblem({ ...project.value, routes: [route] }, credentials)) {
    failure.value = 'Remove secret values before creating a route.';
    return;
  }
  project.value.routes.push(route);
  serverRevision.value++;
  area.value = 'server';
}
function livePage(showInbox = false) {
  if (!native) return;
  inbox.value = showInbox;
  area.value = 'live';
  sidebar.value = false;
}
function replay(incoming: ApiRequest) {
  const index = project.value.requests.length;
  project.value.requests.push(incoming);
  choose(index);
  tab.value = incoming.body ? 'Body' : 'Query';
  status.value = 'Review the local address, then press Send. Original headers were left out.';
}
const opened = ref([0]),
  sidebar = ref(false),
  hidden = ref(new Set<string>());
const checks = computed(() => project.value.checks?.[selected.value] ?? []);
const folder = computed(() => project.value.folders?.[selected.value] ?? []);
function setFolder(event: Event) {
  const paths = (project.value.folders ??= []);
  while (paths.length < project.value.requests.length) paths.push([]);
  paths[selected.value] = (event.target as HTMLInputElement).value
    .split('/')
    .map((x) => x.trim())
    .filter(Boolean)
    .slice(0, 32);
}
const query = ref(''),
  searchBox = ref<HTMLInputElement>(),
  searching = ref(false),
  editing = ref(false),
  rename = ref<TreeRow>(),
  renamed = ref('');
const table = computed(() =>
  response.value && !response.value.more && !response.value.binary ? asTable(readReply(response.value)) : null,
);
const canOpenAnswer = computed(
  () => !!(response.value?.id && !response.value.binary && /(?:^|\b)(?:csv|json)(?:$|\b)/i.test(response.value.mime ?? '')),
);
async function sheetAnswer() {
  const id = response.value?.id;
  if (!id) throw Error();
  return (await call('apiStudio', { ask: { act: 'sheet', id } })) as OpenedFile;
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
const groups = computed(() => treeRows(project.value, hidden.value, query.value));
const capture = computed(() => checks.value.find((c) => c.kind === 'capture'));
const dragging = shallowRef<TreeRow>();
function duplicate(index = selected.value) {
  choose(duplicateRequest(project.value, index));
  query.value = '';
}
function find() {
  sidebar.value = true;
  searching.value = true;
  void nextTick(() => searchBox.value?.focus());
}
function edit() {
  editing.value = true;
  sidebar.value = true;
  void nextTick(() => title.value?.select());
}
function folderDialog(row?: TreeRow) {
  rename.value = row ?? { name: '', index: -1, depth: 0, path: '', parts: [], count: 0 };
  renamed.value = row?.name ?? '';
}
function renameFolder() {
  const current = rename.value;
  if (!current || !renamed.value.trim()) return;
  const target = [...current.parts.slice(0, -1), renamed.value.trim()];
  if (!current.parts.length) {
    const path = renamed.value
      .split('/')
      .map((s) => s.trim())
      .filter(Boolean);
    if (!path.length || path.length > 32 || groups.value.some((row) => row.path === JSON.stringify(path))) return;
    (project.value.groups ??= []).push({ path });
  } else if (!relocate(project.value, current.parts, target)) return;
  rename.value = undefined;
  hidden.value.clear();
  query.value = '';
}
function drop(row: TreeRow) {
  const source = dragging.value;
  dragging.value = undefined;
  if (!source || source.path === row.path) return;
  if (source.index < 0) {
    if (!relocate(project.value, source.parts, [...row.parts, source.name]))
      failure.value = 'Choose a different folder outside this one.';
  } else {
    assignFolder(project.value, source.index, row.parts);
    choose(source.index);
    if (row.index >= 0) move(row.index - source.index);
  }
  hidden.value.clear();
}
function rowKeys(event: KeyboardEvent, row: TreeRow) {
  const current = event.currentTarget as HTMLElement;
  const button = [...current.parentElement!.querySelectorAll<HTMLButtonElement>('[data-tree]')];
  const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
  if (event.key === 'F2') {
    if (row.index >= 0) {
      choose(row.index);
      edit();
    } else folderDialog(row);
  } else if ((event.ctrlKey || event.metaKey) && event.key === 'd' && row.index >= 0) duplicate(row.index);
  else if (step && event.altKey && row.index >= 0) {
    choose(row.index);
    move(step);
  } else if (step) button[button.indexOf(current as HTMLButtonElement) + step]?.focus();
  else if (event.key === 'ArrowLeft' && row.index < 0) hidden.value.add(row.path);
  else if (event.key === 'ArrowRight' && row.index < 0) hidden.value.delete(row.path);
  else return;
  event.preventDefault();
}
const rowMenu = useTemplateRef<InstanceType<typeof ContextMenu>>('rowMenu');
function treeMenu(event: MouseEvent, row: TreeRow) {
  const at = row.index,
    last = project.value.requests.length - 1;
  const chosen = (run: () => void) => () => {
    choose(at);
    if (selected.value === at) run();
  };
  const entries: MenuEntry[] =
    at < 0
      ? [
          { label: 'Rename folder…', icon: 'pen', keys: 'F2', run: () => folderDialog(row) },
          { label: 'New folder…', icon: 'folder', run: () => folderDialog() },
        ]
      : [
          { label: 'Open', icon: 'code', run: () => choose(at) },
          { label: 'Rename…', icon: 'pen', keys: 'F2', divide: true, run: chosen(edit) },
          { label: 'Duplicate', icon: 'copy', keys: label('Mod+D'), run: () => duplicate(at) },
          { label: 'Move up', icon: 'up', disabled: !at, run: chosen(() => move(-1)) },
          { label: 'Move down', icon: 'down', disabled: at === last, run: chosen(() => move(1)) },
          { label: 'Remove', icon: 'trash', divide: true, disabled: !last, run: chosen(removeRequest) },
        ];
  void rowMenu.value?.show(event, entries);
}
async function copyServer() {
  if (mock.port)
    status.value = (await copyToClipboard('http://127.0.0.1:' + mock.port, true)).ok
      ? 'Copied server address.'
      : 'Select the address to copy it.';
}
const focused = ref(false);
const addressParts = computed(() => request.value.address.split(/(\{\{[^{}]+\}\})/g));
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
watch(active, () => resetReply());
function resetReply() {
  if (previous.value) void releaseReply(previous.value);
  if (response.value) void releaseReply(response.value);
  response.value = null;
  sentRequest.value = undefined;
  previous.value = null;
  sendProblem.value = '';
}
function choose(index: number) {
  if (index < 0 || index >= project.value.requests.length || running.value) return;
  if (index !== selected.value) {
    resetReply();
    tab.value = 'Query';
  }
  selected.value = index;
  if (!opened.value.includes(index)) opened.value.push(index);
  area.value = 'requests';
  sidebar.value = false;
}
function closeTab(index: number) {
  opened.value = opened.value.filter((i) => i !== index);
  if (selected.value === index) choose(opened.value.at(-1) ?? 0);
}
function move(delta: number) {
  const from = selected.value,
    to = from + delta;
  if (to < 0 || to >= project.value.requests.length) return;
  opened.value = opened.value.map((i) => (i === from ? to : i > from && i <= to ? i - 1 : i < from && i >= to ? i + 1 : i));
  rearrange(project.value, from, to);
  selected.value = to;
}
const operation = ref(''),
  cancelled = ref(false);
async function cancel() {
  if (!operation.value || cancelled.value) return;
  cancelled.value = true;
  try {
    await cancelApi(operation.value);
  } catch {
    if (sending.value) sendProblem.value = 'Could not cancel this request. Wait for the server to respond.';
  }
}
// Keep the destination of the in-flight request visible even if the user
// starts editing another request while the server is working.
const sentTarget = ref('');
const destination = computed(() =>
  sending.value ? sentTarget.value : area.value === 'live' ? liveDestination.value : displayTarget(ready.value.preview.address),
);
const blockedSend = computed(
  () =>
    busy.value ||
    running.value ||
    !!ready.value.missing.length ||
    !!ready.value.problems.length ||
    !!exchange.value ||
    !!discard.value ||
    !!apiLink.value ||
    !!rename.value ||
    !!pendingFormat.value ||
    !!changed.value ||
    !!recovery.value,
);
async function send() {
  const target = request.value,
    env = environment.value;
  const input = ready.value;
  if (sending.value || blockedSend.value) return;
  const session = environmentId.value;
  const template = { ...blankRequest(), address: target.address, method: target.method };
  operation.value = crypto.randomUUID();
  cancelled.value = false;
  const rules = checks.value.map((c) => ({ ...c }));
  const values = captures.value.get(env) ?? new Map<string, string>();
  // A failed or cancelled step must not leave the previous result active.
  for (const rule of rules) if (rule.kind === 'capture') values.delete(rule.value);
  captures.value.set(env, values);
  sentTarget.value = displayTarget(input.preview.address);
  sending.value = true;
  if (previous.value) void releaseReply(previous.value);
  previous.value = response.value;
  response.value = null;
  sendProblem.value = '';
  try {
    const sent = await sendApi(input.request, input.secrets, operation.value, session, {
      protected: active.value.protected,
      uploads: uploads.value,
    });
    const reply = await checkedReply(sent, rules, () => cancelled.value).catch(() => sent);
    if (!project.value.requests.includes(target) || session !== environmentId.value || cancelled.value) {
      void releaseReply(reply);
      if (cancelled.value) sendProblem.value = 'Request cancelled. Send again when ready.';
      return;
    }
    if (target !== request.value) {
      void releaseReply(reply);
      return;
    }
    sentRequest.value = template;
    response.value = reply;
    const { captured, results } = evaluate(reply, rules);
    if (
      results.some((result) => !result.ok) ||
      (!rules.some((rule) => rule.kind !== 'capture') && (reply.status < 200 || reply.status >= 300))
    )
      return;

    for (const [name, value] of captured) values.set(name, value);
    captures.value.set(env, values);
  } catch (e) {
    if (target === request.value && session === environmentId.value)
      sendProblem.value = cancelled.value ? 'Request cancelled. Send again when ready.' : explain(asError(e)).title;
  } finally {
    operation.value = '';
    sending.value = false;
    if (mock.port) void refresh().catch(() => {});
  }
}
function openResult(index: number, reply: Reply | null) {
  choose(index);
  resetReply();
  response.value = reply;
}
function section(name: typeof tab.value) {
  area.value = 'requests';
  tab.value = name;
}
function historyPage() {
  area.value = 'history';
}
function openRun() {
  area.value = 'run';
}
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
    { label: 'History', run: historyPage },
  ],
  Request: [{ label: 'New request', run: addRequest }, ...tabs.map((name) => ({ label: name, run: () => section(name) }))],
  Run: [
    { label: 'Run folder', run: openRun },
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
  resetReply();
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
        <button type="button" class="btn quiet" :aria-pressed="area === 'run'" @click="openRun">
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
            @click="
              area = id;
              sidebar = false;
            "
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
        <button title="History" aria-label="History" class="btn quiet" type="button" @click="historyPage">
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
    <div class="surface" :key="generation">
      <aside
        v-if="area !== 'run'"
        class="rail scroll"
        :class="{ shown: sidebar }"
        aria-label="Request list"
        @keydown.esc.stop="sidebar = false"
      >
        <div class="line">
          <strong class="grow">Requests</strong>
          <button class="btn quiet" type="button" title="New folder" aria-label="New folder" @click="folderDialog()">
            <AppIcon name="folder" :size="15" />
          </button>
          <button class="btn quiet" type="button" title="Add request" aria-label="Add request" @click="addRequest">
            <AppIcon name="plus" :size="16" />
          </button>
          <button class="btn quiet narrow" type="button" aria-label="Close list" @click="sidebar = false">
            <AppIcon name="close" :size="16" />
          </button>
        </div>
        <input
          v-if="searching"
          ref="searchBox"
          type="search"
          class="input search"
          v-model="query"
          aria-label="Search requests"
          placeholder="Find requests"
          @keydown.esc.stop="
            query = '';
            searching = false;
          "
        />
        <p v-if="!groups.length" class="hint">No matching requests.</p>
        <ContextMenu ref="rowMenu" label="Request" />
        <template v-for="row in groups" :key="row.path">
          <button
            type="button"
            class="branch"
            v-if="row.index < 0"
            title="Press F2 or double-click to rename"
            data-tree
            draggable="true"
            @dragstart="dragging = row"
            @dragend="dragging = undefined"
            @dragover.prevent
            @drop.prevent="drop(row)"
            @dblclick="folderDialog(row)"
            @contextmenu="treeMenu($event, row)"
            @keydown="rowKeys($event, row)"
            :aria-expanded="!hidden.has(row.path)"
            :style="{ paddingLeft: 8 + Math.min(8, row.depth) * 12 + 'px' }"
            @click="hidden.has(row.path) ? hidden.delete(row.path) : hidden.add(row.path)"
          >
            <AppIcon :name="hidden.has(row.path) ? 'chevron' : 'down'" :size="14" /><AppIcon name="folder" :size="16" /><span
              class="clip"
              >{{ row.name }}</span
            ><span class="count">{{ row.count }}</span>
          </button>
          <button
            type="button"
            v-else
            class="branch"
            title="F2 to edit · Ctrl+D to duplicate"
            data-tree
            :data-request="row.index"
            draggable="true"
            @dragstart="dragging = row"
            @dragend="dragging = undefined"
            @dragover.prevent
            @drop.prevent="drop(row)"
            @dblclick="edit"
            @contextmenu="treeMenu($event, row)"
            @keydown="rowKeys($event, row)"
            :aria-pressed="selected === row.index && area === 'requests'"
            :style="{ paddingLeft: 8 + Math.min(8, row.depth) * 12 + 'px' }"
            @click="choose(row.index)"
          >
            <b :data-method="project.requests[row.index]?.method">{{ project.requests[row.index]?.method }}</b><span
              class="clip"
              >{{ row.name || 'Untitled' }}</span
            >
          </button>
        </template>
        <button type="button" class="btn quiet detail-toggle" :aria-expanded="editing" @click="editing = !editing">
          <AppIcon name="pen" :size="14" />Request details
        </button>
        <section class="details" v-show="editing">
          <label
            >Request name<input ref="title" v-model="request.name" class="input" aria-label="Request name" autocomplete="off"
          /></label>
          <label
            >Description<input v-model="request.description" class="input" aria-label="Request description" autocomplete="off"
          /></label>
          <label
            >Folder path<input
              :value="folder.join(' / ')"
              class="input"
              aria-label="Folder path"
              placeholder="Users / New"
              autocomplete="off"
              @change="setFolder"
          /></label>
          <div class="line">
            <button class="btn quiet" type="button" title="Duplicate request" aria-label="Duplicate request" @click="duplicate()">
              <AppIcon name="copy" :size="16" />
            </button>
            <button
              class="btn quiet"
              type="button"
              title="Move up"
              aria-label="Move request up"
              :disabled="!selected"
              @click="move(-1)"
            >
              <AppIcon name="up" :size="16" />
            </button>
            <button
              class="btn quiet"
              type="button"
              title="Move down"
              aria-label="Move request down"
              :disabled="selected === project.requests.length - 1"
              @click="move(1)"
            >
              <AppIcon name="down" :size="16" />
            </button>
            <button
              class="btn quiet"
              type="button"
              title="Remove request"
              aria-label="Remove request"
              :disabled="project.requests.length < 2"
              @click="removeRequest"
            >
              <AppIcon name="trash" :size="16" />
            </button>
          </div>
        </section>
        <button
          type="button"
          class="branch heading"
          @click="
            area = 'samples';
            sidebar = false;
          "
        >
          <AppIcon name="table" :size="16" />Sample data<span class="count">{{ project.samples.tables.length }}</span>
        </button>
        <button
          v-for="(t, i) of project.samples.tables"
          :key="i"
          type="button"
          class="branch"
          @click="
            area = 'samples';
            sidebar = false;
          "
        >
          <AppIcon name="table" :size="15" /><span class="clip">{{ t.name }}</span
          ><span class="count">{{ t.rows }}</span>
        </button>
        <strong class="heading">This computer</strong>
        <button
          type="button"
          class="branch"
          @click="
            area = 'server';
            sidebar = false;
          "
        >
          <AppIcon name="desktop" :size="16" />Mock server<span class="count">{{ mock.port || 'Off' }}</span>
        </button>
        <button
          type="button"
          class="branch"
          @click="
            area = 'server';
            sidebar = false;
          "
        >
          Routes<span class="count">{{ project.routes.length }}</span>
        </button>
        <button v-if="native && area !== 'live'" type="button" class="branch" @click="livePage(true)">
          <AppIcon name="history" :size="16" />Webhook inbox
        </button>
      </aside>
      <div v-show="area === 'requests'" class="workspace" ref="workspace" :style="{ '--split': split + '%' }">
        <section class="request-editor" aria-label="Request editor">
          <div v-if="opened.length > 1" class="opened scroll">
            <div v-for="index in opened" :key="index" class="inline">
              <button type="button" class="btn quiet" :aria-pressed="selected === index" @click="choose(index)">
                <span class="clip">{{ project.requests[index]?.name || 'Untitled' }}</span>
              </button>
              <button type="button" class="btn quiet" :aria-label="'Close request ' + (index + 1)" @click="closeTab(index)">
                <AppIcon name="close" :size="14" />
              </button>
            </div>
          </div>
          <div class="address">
            <select class="select" aria-label="Method" v-model="request.method" :data-method="request.method">
              <option v-for="method in methods" :key="method">{{ method }}</option>
            </select>
            <div class="address-entry" :class="{ decorated: !focused && addressParts.length > 1 && !ready.blocked }">
              <input
                class="input"
                v-model="request.address"
                aria-label="Address"
                placeholder="http://127.0.0.1:8080/"
                autocomplete="off"
                spellcheck="false"
                @focus="focused = true"
                @blur="focused = false"
              />
              <span v-if="!focused && addressParts.length > 1 && !ready.blocked" class="tokens" aria-hidden="true"
                ><span
                  v-for="(token, i) in addressParts"
                  :key="i"
                  :class="{ variable: i % 2, missing: i % 2 && ready.missing.includes(token.slice(2, -2).trim()) }"
                  >{{ token }}</span
                ></span
              >
              <button
                v-if="mock.port"
                type="button"
                class="btn quiet use"
                aria-label="Use server address"
                title="Use server address"
                @click="useServer"
              >
                <AppIcon name="link" :size="15" />
              </button>
            </div>
            <button
              type="button"
              class="btn primary"
              :aria-label="sending ? 'Cancel request' : 'Send request'"
              :title="sending ? 'Cancel request' : destination + ' · Ctrl+Enter'"
              :disabled="sending ? cancelled : blockedSend"
              @click="sending ? cancel() : send()"
            >
              <AppIcon :name="sending ? 'close' : 'play'" :size="15" />{{ sending ? 'Cancel' : 'Send' }}
            </button>
          </div>

          <p v-if="ready.missing.length" class="problem" role="status">
            Enter {{ ready.missing.join(', ') }} in Variables or the marked secret fields.
          </p>
          <p v-for="issue in ready.problems" :key="issue" class="problem" role="status">{{ issue }}</p>
          <div class="section-tabs" role="group" aria-label="Request sections">
            <button
              type="button"
              v-for="part in tabs.filter((x) => x !== 'Variables')"
              :key="part"
              class="btn quiet"
              :aria-pressed="tab === part"
              @click="tab = part"
            >
              {{ part }}
            </button>
            <select
              v-if="tab === 'Body'"
              class="select kind"
              aria-label="Body type"
              :value="request.format"
              @change="changeFormat"
            >
              <option value="xml">XML</option>
              <option value="multipart">Multipart</option>
              <option value="file">File</option>
              <option value="json">JSON</option>
              <option value="form">Form</option>
              <option value="text">Text</option>
              <option value="graphql">GraphQL</option>
            </select>
          </div>
          <div class="edit-body" :class="{ raw: tab === 'Body' }">
            <FieldList v-if="tab === 'Query'" :fields="request.query" label="Parameter" :secrets="credentials" />
            <FieldList v-if="tab === 'Headers'" :fields="request.headers" label="Header" :secrets="credentials" />
            <SignIn
              v-if="tab === 'Sign-in'"
              :key="selected"
              :project="project"
              :index="selected"
              :environment="active"
              :environment-id="environmentId"
              :credentials="credentials"
              :address="ready.preview.address"
            />
            <CheckEditor
              v-if="tab === 'Checks' || tab === 'Before and after'"
              :project="project"
              :index="selected"
              :capture="tab === 'Before and after'"
            />
            <BodyEditor
              v-if="tab === 'Body'"
              :key="selected"
              external-type
              :missing="ready.missing"
              :request="request"
              :credentials="credentials"
              :uploads="uploads"
            />
            <template v-if="tab === 'Variables'">
              <div class="line">
                <input v-model="active.name" class="input grow" aria-label="Environment name" autocomplete="off" />
                <button type="button" class="btn" @click="addEnvironment">Add environment</button>
                <button
                  type="button"
                  class="btn quiet"
                  :disabled="project.environments.length < 2"
                  aria-label="Remove environment"
                  @click="removeEnvironment"
                >
                  <AppIcon name="trash" :size="16" />
                </button>
              </div>
              <label
                ><input type="checkbox" v-model="active.protected" aria-label="Protected environment" /> Protect this
                environment</label
              >
              <p class="hint">Confirm before sending POST, PUT, PATCH or DELETE requests.</p>
              <FieldList :fields="active.variables" label="Variable" :secrets="credentials" />
              <ApiAccess />
            </template>
            <template v-if="tab === 'Code'">
              <div class="line">
                <select class="select" aria-label="Code language" v-model="language">
                  <option v-for="lang in languages" :key="lang">{{ lang }}</option>
                </select>
                <button type="button" class="btn" :disabled="!canCopy" @click="copyCode">
                  <AppIcon name="copy" :size="16" />Copy code
                </button>
                <span class="hint">Secret values are left out.</span>
              </div>
              <pre v-if="canCopy" class="selectable scroll"><code>{{examples[language]}}</code></pre>
            </template>
            <p v-if="tab === 'Variables' && captures.get(environment)?.size" class="hint">
              Available from answers · {{ [...captures.get(environment)!.keys()].join(', ') }}
            </p>
            <p v-if="!['Body', 'Checks', 'Before and after', 'Code', 'Sign-in'].includes(tab)" class="hint">
              Use <code v-pre>{{ name }}</code> for a variable. Keep passwords and tokens in secret variables.
            </p>
          </div>
          <div v-if="tab !== 'Before and after'" class="after">
            <strong>After the answer</strong>
            <button class="btn quiet" type="button" @click="section('Before and after')">
              <template v-if="capture"
                >Keep <code>{{ capture.field }}</code> as <code>&#123;&#123;{{ capture.value }}&#125;&#125;</code> for the next
                requests</template
              >
              <template v-else>Keep a value for the next requests</template>
              <AppIcon name="plus" :size="15" />
            </button>
            <span class="hint"><AppIcon name="lock" :size="14" />Secret values are never saved in the project.</span>
          </div>
        </section>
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
            :problem="sendProblem"
            :busy="sending"
            :checks="checks"
            :curl="canCopy ? examples.cURL : ''"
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
    <ModalDialog v-if="pendingFormat" title="Change body type?" @close="pendingFormat = ''">
      <p>Changing this type clears the current body, variables and attachments. It leaves files on your computer untouched.</p>
      <div class="actions">
        <button class="btn" type="button" @click="replaceBody">Change body</button>
        <button class="btn" type="button" autofocus @click="pendingFormat = ''">Keep body</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="rename" :title="rename.path ? 'Rename folder' : 'New folder'" @close="rename = undefined">
      <input
        v-model="renamed"
        class="input"
        aria-label="Folder name"
        :placeholder="rename.path ? 'Folder name' : 'Users / New'"
        @keydown.enter.stop="renameFolder"
        autofocus
      />
      <p class="hint">Use a different name from existing folders.</p>
      <div class="actions">
        <button type="button" class="btn" @click="rename = undefined">Cancel</button
        ><button type="button" class="btn primary" @click="renameFolder" :disabled="!renamed.trim()">Save folder</button>
      </div>
    </ModalDialog>
    <ExchangeDialog
      v-if="exchange"
      :project="project"
      :credentials="credentials"
      :environment="environment"
      :mode="exchange"
      @close="exchange = undefined"
      @import="load"
    />
    <ModalDialog
      v-if="apiLink && !recovery && !discard && !busy && !sending && !running"
      title="Open linked request?"
      @close="apiLink = undefined"
    >
      <p>{{ apiLink.file.name }} · Request {{ apiLink.request }}</p>
      <p>Opening this project closes the current one and stops its mock server. No request will be sent.</p>
      <div class="actions">
        <button type="button" class="btn" @click="apiLink = undefined">Cancel</button>
        <button type="button" class="btn primary" @click="replace('linked')">Open linked request</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="recovery" title="Recover unsaved work?" @close="recover">
      <p>{{ recovery.name }} was left unsaved. Secret values were left out.</p>
      <div class="actions">
        <button type="button" class="btn" autofocus @click="recover">Recover project</button>
        <button type="button" class="btn danger" @click="selectFile()">Discard recovery</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="changed" title="The project changed outside QuireHut" @close="changed = false">
      <p>The original file has been moved or edited. Save a separate copy to keep both versions.</p>
      <div class="actions">
        <button type="button" class="btn" autofocus @click="save(false, true)">Save a copy</button>
        <button type="button" class="btn" @click="changed = false">Keep editing</button>
      </div>
    </ModalDialog>
    <ModalDialog
      v-if="discard"
      title="Discard this project’s changes?"
      @close="
        discard = undefined;
        incoming = undefined;
      "
    >
      <p>Unsaved edits and temporary secret values will be lost when you switch projects.</p>
      <div class="actions">
        <button class="btn danger" type="button" @click="apply(discard)">Discard changes</button>
        <button
          class="btn primary"
          type="button"
          autofocus
          @click="
            discard = undefined;
            incoming = undefined;
          "
        >
          Keep editing
        </button>
      </div>
    </ModalDialog>
  </section>
</template>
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
.line,
.inline,
.areas,
.address,
footer,
.local,
.after span,
.opened {
  display: flex;
  align-items: center;
  min-width: 0;
  gap: 8px;
}
.areas {
  gap: 2px;
  flex: none;
}
.line {
  flex-wrap: wrap;
}
.grow {
  flex: 1;
  min-width: 0;
}
.inline .input,
.inline .select {
  min-width: 0;
  width: 0;
  flex: 1;
  color: var(--ink);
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
.rail {
  flex: 0 0 236px;
  width: 236px;
  background: color-mix(in srgb, var(--sunken), var(--panel) 62%);
  border-right: 1px solid var(--line);
  padding: 10px 8px;
  min-width: 0;
}
.rail > .line {
  padding: 0 4px 0 8px;
  gap: 2px;
  color: var(--muted);
  font-size: 12px;
}
.rail .btn {
  padding: 4px 6px;
}
.branch,
.heading {
  display: flex;
  align-items: center;
  gap: 8px;
  text-align: left;
  width: 100%;
  min-height: 32px;
  border: 0;
  border-radius: 8px;
  padding: 4px 8px;
  color: var(--ink);
  background: none;
  line-height: 20px;
  cursor: pointer;
}
.branch:hover {
  background: var(--sunken);
}
.branch[aria-pressed='true'],
.opened .btn[aria-pressed='true'] {
  background: var(--api-soft);
  color: var(--api-ink);
  font-weight: 600;
}
.branch svg {
  flex: none;
}
.count {
  color: var(--muted);
  margin-left: auto;
  font-variant-numeric: tabular-nums;
  font-size: 12px;
}
.branch b {
  font-weight: 600;
  font-size: 11px;
  min-width: 48px;
}
[data-method='GET'] {
  color: var(--tint-ink);
}
[data-method='POST'] {
  color: var(--warn);
}
[data-method='PUT'],
[data-method='PATCH'] {
  color: var(--api-blue);
}
[data-method='DELETE'] {
  color: var(--danger);
}
.heading {
  font-size: 12px;
  font-weight: 600;
  color: var(--muted);
  margin-top: 16px;
}
strong.heading {
  cursor: default;
}
.detail-toggle {
  color: var(--muted);
  margin-top: 4px;
}
.search {
  width: 100%;
  margin-bottom: 6px;
}
.details {
  display: grid;
  gap: 6px;
  padding: 4px;
}
.details label {
  display: grid;
  font-size: 12px;
  color: var(--muted);
  gap: 4px;
  min-width: 0;
}
.details .input {
  width: 100%;
  color: var(--ink);
}
.workspace {
  flex: 1;
  min-width: 0;
  display: grid;
  grid-template-columns: minmax(0, calc(var(--split) - 1px)) 1px minmax(0, 1fr);
  grid-template-rows: minmax(0, 1fr);
}
.request-editor {
  min-width: 0;
  display: flex;
  flex-direction: column;
  container: editor / inline-size;
  overflow: auto;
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
.opened {
  flex: none;
  border-bottom: 1px solid var(--line);
  gap: 2px;
}
.opened .inline {
  flex: none;
  gap: 0;
  max-width: 210px;
}
.opened .btn {
  border: none;
  min-width: 0;
  padding: 4px 8px;
}
.address {
  flex: none;
  padding: 12px 14px 8px;
}
.address .select {
  width: 98px;
  font-weight: 600;
  border-color: var(--line);
}
.address .input {
  flex: 1;
  min-width: 0;
  width: 0;
  font: 13px/20px var(--mono);
  border-color: var(--line);
}
.address .btn,
.address .select,
.address .input {
  height: 36px;
}
.address .btn {
  min-width: 78px;
}

.address-entry {
  position: relative;
  display: flex;
  align-items: center;
  min-width: 0;
  flex: 1;
}
.address-entry .input {
  padding-right: 34px;
}
.address-entry.decorated .input {
  color: transparent;
}
.address-entry .tokens {
  position: absolute;
  left: 10px;
  right: 34px;
  white-space: pre;
  overflow: hidden;
  text-overflow: ellipsis;
  pointer-events: none;
}
.address-entry .tokens,
.address-entry input.input {
  font: 13px/1.6 var(--mono);
}
.tokens .variable {
  padding: 2px 6px;
  margin-right: 6px;
  border-radius: 4px;
  color: var(--api-ink);
  background: var(--api-soft);
}
.tokens .missing {
  color: var(--danger);
  background: var(--danger-tint);
}
.address-entry .btn.use {
  position: absolute;
  right: 1px;
  top: 2px;
  min-width: 30px;
  width: 30px;
  height: 30px;
  padding: 0;
  color: var(--muted);
}
.kind {
  font-size: 12px;
  width: auto;
  min-width: 74px;
  padding: 3px 20px 4px 3px;
  border: 0;
  color: var(--tint-ink);
  margin-left: auto;
}
.edit-body.raw {
  padding: 0;
}
.edit-body.raw .hint {
  padding: 0 12px;
}
.edit-body.raw .body-code {
  --size: 13px;
  min-height: 180px;
}
.body-code :deep(.current) {
  background: transparent;
}
.body-code :deep(textarea:focus-visible) {
  outline: 2px solid var(--api-accent);
  outline-offset: -2px;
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

.api-studio :deep(.section-tabs) {
  display: flex;
  gap: 14px;
  padding: 0 14px;
  border-bottom: 1px solid var(--line);
  overflow-x: auto;
  scrollbar-width: thin;
  flex: none;
}
.api-studio :deep(.section-tabs .btn) {
  flex: none;
  padding: 6px 1px 9px;
  border: 0;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  color: var(--muted);
  font-size: 13px;
  background: none;
}
.api-studio :deep(.section-tabs .btn[aria-pressed='true']) {
  color: var(--ink);
  border-color: var(--api-accent);
  font-weight: 600;
}
.api-studio :deep(.section-tabs .btn:hover) {
  color: var(--ink);
}
.edit-body {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
  padding: 12px 16px;
}
.edit-body .inline .select {
  flex: none;
  width: auto;
}
.edit-body pre,
.body {
  font: 13px/1.65 var(--mono);
  min-height: 180px;
  white-space: pre;
  resize: vertical;
  max-width: 100%;
  margin: 0;
  flex: 1;
}
.after {
  border-top: 1px solid var(--line);
  padding: 12px 16px;
  display: grid;
  gap: 5px;
  font-size: 12px;
  color: var(--muted);
}
.after .btn {
  justify-content: flex-start;
  padding: 3px 0;
  color: var(--ink);
  white-space: normal;
  flex-wrap: wrap;
  text-align: left;
}
.after .btn svg {
  margin-left: auto;
}
code {
  font: 13px/1.5 var(--mono);
  padding: 2px 6px;
  background: var(--api-soft);
  color: var(--api-ink);
  border-radius: 5px;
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
  .request-editor {
    flex: 0 0 auto;
    min-height: 240px;
    overflow: visible;
  }
  .divider {
    display: none;
  }
  .result {
    border-top: 1px solid var(--line);
    min-height: 402px;
    flex: 1;
  }
  .edit-body {
    min-height: 90px;
  }
  .after {
    padding: 8px 14px;
  }
  .after,
  .after .hint {
    font-size: 12px;
  }
  .long {
    display: none;
  }
  .api-studio :deep(.commands) .btn {
    padding-inline: 6px;
  }
  .edit-body.raw .body-code {
    min-height: 154px;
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
  .rail {
    display: none;
  }
  .rail.shown {
    display: block;
    position: absolute;
    z-index: 5;
    inset: 0 auto 0 0;
    box-shadow: var(--shadow-2);
    background: var(--panel);
  }
  .api-studio .narrow {
    display: flex;
  }
}
@container editor (max-width:420px) {
  .address .select {
    width: 83px;
  }
  .address .btn {
    min-width: 60px;
    padding: 6px;
  }
  .address {
    padding-inline: 8px;
    gap: 6px;
  }
}
.outside {
  color: var(--warn);
  font-weight: 600;
  max-width: 60%;
  overflow-wrap: anywhere;
}
</style>
