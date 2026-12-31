import { computed, inject, nextTick, reactive, ref, shallowRef, toRaw, watch, type ComputedRef, type InjectionKey } from 'vue';
import type { ApiField } from '@/bindings/ApiField';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiRequest } from '@/bindings/ApiRequest';
import type { ApiUpload } from '@/bindings/ApiUpload';
import { remembered } from '@/components/work/panels';
import { native } from '@/lib/bridge';
import { withCaptured } from './checks';
import { createConsole } from './console';
import type { WebhookTest } from './live';
import { mock } from './mock';
import {
  blankProject,
  blankRequest,
  prepare,
  readyRequest,
  sensitive,
  serializable,
  storedRequest,
  type Secrets,
  type SessionRequest,
} from './request';
import { rearrange } from './runner';
import { assignFolder, duplicateRequest, relocate, treeRows, type TreeRow } from './tree';
import { basicSignIns, createReader, secretForms } from './variables';

export type Area = 'requests' | 'environments' | 'samples' | 'server' | 'run' | 'history' | 'live';
export const sections = ['Query', 'Headers', 'Body', 'Sign-in', 'Checks', 'Before and after', 'Code', 'Notes'] as const;
export type Section = (typeof sections)[number];

/** Below this width the list opens over the work. */
const narrow = () => window.innerWidth < 960;

/** The open project and what is chosen in it. Every part of the studio shares this one state. */
export function createSession() {
  const area = ref<Area>('requests'),
    tab = ref<Section>('Query');
  const project = ref(blankProject());
  const generation = ref(0);
  const log = createConsole();
  const credentials: Secrets = reactive(new Map());
  const selected = ref(0),
    environment = ref(0);
  const request = computed<SessionRequest>(() => project.value.requests[selected.value]!);
  const active = computed(() => project.value.environments[environment.value]!);
  // Use a fresh scope per environment object, even across imports with identical names.
  const scopes = new WeakMap<object, string>();
  const environmentId = computed(() => {
    const key = active.value;
    if (!scopes.has(key)) scopes.set(key, crypto.randomUUID());
    return scopes.get(key)!;
  });
  const attachments = new WeakMap<object, ApiUpload[]>();
  const uploads = computed(() => {
    const key = request.value;
    if (!attachments.has(key)) attachments.set(key, reactive<ApiUpload[]>([]));
    return attachments.get(key)!;
  });
  const captures = ref(new Map<number, Map<string, string>>());
  /** An environment with the values that were kept from answers. */
  const filled = (index: number) => withCaptured(project.value.environments[index]!, captures.value.get(index) ?? new Map());
  const scope = computed(() => filled(environment.value));
  const signIns = computed(() => basicSignIns(project.value));
  // Typing in a request does not work out the variables again.
  const reader = computed(() => createReader(scope.value, credentials, undefined, signIns.value));
  const ready = computed(() => prepare(readyRequest(project.value, selected.value), scope.value, credentials, reader.value));
  /** Every form of every secret. Nothing that holds one may be saved, shown or served. */
  const known = computed(() =>
    secretForms(
      [...project.value.environments, ...project.value.environments.map((_, i) => filled(i))],
      credentials,
      signIns.value,
    ),
  );
  const status = ref(''),
    failure = ref(''),
    busy = ref(false),
    sending = ref(false),
    running = ref(false);
  // A large project is written again after each key. Only the request that changed is worth the work.
  const texts = new WeakMap<ApiRequest, ComputedRef<string>>();
  function requestText(request: ApiRequest) {
    const key = toRaw(request);
    let text = texts.get(key);
    if (!text) texts.set(key, (text = computed(() => JSON.stringify(storedRequest(request)))));
    return text.value;
  }
  const file = computed(() => {
    const rest = JSON.stringify({ ...serializable({ ...project.value, requests: [] }), requests: undefined });
    return rest.slice(0, -1) + ',"requests":[' + project.value.requests.map(requestText).join() + ']}';
  });
  const baseline = ref(file.value);
  const dirty = computed(() => file.value !== baseline.value);
  watch(
    file,
    () => {
      status.value = '';
      failure.value = '';
    },
    { flush: 'sync' },
  );

  // What the file holds for each request, so that a tab can say that its request is not saved yet.
  const stored = computed(() => {
    if (!baseline.value) return [];
    const saved = JSON.parse(baseline.value) as ApiProject;
    return saved.requests.map((_, i) => piece(saved, i));
  });
  const piece = (from: ApiProject, i: number) => JSON.stringify([storedRequest(from.requests[i]!), from.folders?.[i] ?? []]);
  const unsaved = (i: number) => dirty.value && !!project.value.requests[i] && !kept.value.has(piece(project.value, i));
  const kept = computed(() => new Set(stored.value));

  const opened = ref([0]),
    /** In a narrow window the list lies over the work until something is chosen in it. */
    sidebar = ref(false),
    list = remembered<boolean>('api.list', true),
    hidden = ref(new Set<string>()),
    query = ref('');
  const rename = ref<TreeRow>(),
    renamed = ref('');
  const checks = computed(() => request.value.checks ?? []);
  const folder = computed(() => project.value.folders?.[selected.value] ?? []);
  const groups = computed(() => treeRows(project.value, hidden.value, query.value));
  // The answer belongs to the request and environment it was sent from.
  const forget = new Set<() => void>();
  const left = () => forget.forEach((run) => run());
  watch(active, left);

  function choose(index: number) {
    if (index < 0 || index >= project.value.requests.length || running.value) return;
    if (index !== selected.value) {
      left();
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
  function addRequest() {
    project.value.requests.push(blankRequest());
    const index = project.value.requests.length - 1;
    if (project.value.folders) assignFolder(project.value, index, folder.value);
    choose(index);
    tab.value = 'Query';
    edit();
  }
  type Removed = {
    request: ApiRequest;
    index: number;
    folder: string[];
    secrets: [ApiField, string][];
    message: string;
  };
  /** The requests that were removed since this project was opened. Their secret values stay in memory only. */
  const removed = shallowRef<Removed[]>([]);
  watch(project, () => (removed.value = []), { flush: 'sync' });
  function removeRequest() {
    if (project.value.requests.length < 2) return;
    const old = selected.value,
      item = toRaw(request.value);
    const secrets: [ApiField, string][] = [];
    for (const field of [...item.headers, ...item.query, ...(item.fields ?? [])]) {
      const value = credentials.get(field);
      if (value) secrets.push([field, value]);
      credentials.delete(field);
    }
    const kept = { request: item, index: old, folder: [...folder.value], secrets };
    opened.value = opened.value.filter((i) => i !== old).map((i) => (i > old ? i - 1 : i));
    left();
    rearrange(project.value, old);
    // The next request takes the place of the removed one.
    selected.value = Math.min(old, project.value.requests.length - 1);
    choose(selected.value);
    status.value = 'Removed ' + (item.name.trim() || 'the request') + '.';
    removed.value = [...removed.value, { ...kept, message: status.value }];
    void nextTick(() => landing.value++);
  }
  /** Puts the request that was removed last back where it was, with everything that belongs to it. */
  function restoreRequest() {
    const item = removed.value.at(-1);
    if (!item || running.value) return;
    removed.value = removed.value.slice(0, -1);
    const last = project.value.requests.push(item.request) - 1,
      index = Math.min(item.index, last);
    if (project.value.folders || item.folder.length) assignFolder(project.value, last, item.folder);
    rearrange(project.value, last, index);
    for (const [field, value] of item.secrets) credentials.set(field, value);
    left();
    opened.value = opened.value.map((i) => (i >= index ? i + 1 : i));
    selected.value = index;
    choose(index);
    status.value = item.message.replace('Removed', 'Brought back');
    void nextTick(() => landing.value++);
  }
  function duplicate(index = selected.value) {
    choose(duplicateRequest(project.value, index));
    query.value = '';
  }
  /** Asks for the keyboard focus on the chosen request, after the focused one went away. */
  const landing = ref(0);
  /** The request whose name is being changed in the list. */
  const editing = ref(-1);
  function openList() {
    area.value = 'requests';
    if (narrow()) sidebar.value = true;
    else list.value = true;
  }
  function toggleList() {
    if (narrow()) sidebar.value = !sidebar.value;
    else list.value = !list.value;
  }
  function edit() {
    openList();
    // A search that leaves the request out would hide its name.
    if (!groups.value.some((row) => row.index === selected.value)) query.value = '';
    editing.value = selected.value;
  }
  const finding = ref(0);
  function find() {
    openList();
    void nextTick(() => finding.value++);
  }
  function setFolder(event: Event) {
    const path = (event.target as HTMLInputElement).value
      .split('/')
      .map((x) => x.trim())
      .filter(Boolean)
      .slice(0, 32);
    if (path.length || folder.value.length) assignFolder(project.value, selected.value, path);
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
      project.value.groups ??= [];
      project.value.groups.push({ path });
    } else if (!relocate(project.value, current.parts, target)) return;
    rename.value = undefined;
    hidden.value.clear();
    query.value = '';
  }
  function drop(source: TreeRow | undefined, row: TreeRow) {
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

  function addEnvironment() {
    const all = project.value.environments;
    all.push({ name: 'Environment ' + (all.length + 1), variables: [] });
    environment.value = all.length - 1;
    show('environments');
  }
  /** Leads to the place where the value of a variable is entered, and adds the variable when there is none. */
  function editVariable(name: string) {
    const list = active.value.variables;
    let at = list.findIndex((f) => f.name.trim() === name);
    if (at < 0) at = list.push(sensitive(name) ? { kind: 'secret', name } : { kind: 'plain', name, value: '' }) - 1;
    show('environments');
    wanted.value = at;
  }
  /** The variable whose value should get the keyboard focus. */
  const wanted = ref(-1);
  function removeEnvironment() {
    if (project.value.environments.length < 2) return;
    for (const field of active.value.variables) credentials.delete(field);
    const old = environment.value;
    environment.value = Math.max(0, old - 1);
    project.value.environments.splice(old, 1);
    captures.value.clear();
  }
  function useServer() {
    const server = 'http://127.0.0.1:' + mock.port;
    // An address that starts with a variable keeps it, so that every request with it follows.
    const name = /^\{\{([^{}\r\n]+)\}\}(?=\/|$)/.exec(request.value.address.trim())?.[1]?.trim();
    const list = active.value.variables;
    const at = list.findIndex((f) => f.name.trim() === name);
    if (name && list[at]?.kind !== 'secret') {
      list.splice(at < 0 ? list.length : at, at < 0 ? 0 : 1, { kind: 'plain', name, value: server });
      status.value = name + ' is now ' + server + '.';
    } else request.value.address = server + (project.value.routes.find((r) => r.method === 'GET')?.path ?? '/');
  }

  const inbox = ref(false);
  function section(name: Section) {
    area.value = 'requests';
    tab.value = name;
  }
  function show(next: Area) {
    area.value = next;
    sidebar.value = false;
  }
  function livePage(showInbox = false) {
    if (!native) return;
    inbox.value = showInbox;
    show('live');
  }
  function replay(incoming: ApiRequest) {
    const index = project.value.requests.length;
    project.value.requests.push(incoming);
    choose(index);
    tab.value = incoming.body ? 'Body' : 'Query';
    status.value = 'Review the local address, then press Send. Original headers were left out.';
  }
  /** Puts the tests of a webhook into a folder of their own, so that they can run together. */
  function addWebhookTests(tests: WebhookTest[]) {
    const first = project.value.requests.length,
      taken = new Set(project.value.folders?.map((path) => path[0]));
    let name = 'Webhook tests';
    for (let n = 2; taken.has(name); n++) name = 'Webhook tests ' + n;
    for (const { request, header, value } of tests) {
      const at = project.value.requests.push(request) - 1;
      assignFolder(project.value, at, [name]);
      // The map looks fields up as the project hands them out.
      const field = header && project.value.requests[at]!.headers[0];
      if (field && value) credentials.set(field, value);
    }
    choose(first);
    status.value =
      `Added ${tests.length} requests to ${name}. Review the local address, then run the folder. ` +
      'The signatures stay in this session.';
  }
  return {
    area,
    tab,
    project,
    generation,
    log,
    credentials,
    known,
    selected,
    environment,
    request,
    active,
    environmentId,
    uploads,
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
    unsaved,
    opened,
    sidebar,
    list,
    editing,
    hidden,
    query,
    rename,
    renamed,
    checks,
    folder,
    groups,
    forget,
    landing,
    finding,
    inbox,
    choose,
    closeTab,
    move,
    addRequest,
    removeRequest,
    removed,
    restoreRequest,
    duplicate,
    edit,
    find,
    openList,
    toggleList,
    setFolder,
    folderDialog,
    renameFolder,
    drop,
    addEnvironment,
    editVariable,
    wanted,
    removeEnvironment,
    useServer,
    section,
    show,
    livePage,
    replay,
    addWebhookTests,
  };
}
export type Session = ReturnType<typeof createSession>;
export const sessionKey: InjectionKey<Session> = Symbol('API project');
export function useSession() {
  const session = inject(sessionKey);
  if (!session) throw Error('Missing API project');
  return session;
}
