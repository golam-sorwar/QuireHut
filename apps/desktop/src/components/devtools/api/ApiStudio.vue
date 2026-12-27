<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, useSlots, watch } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import ModeBar from '../ModeBar.vue';
import { call } from '@/lib/bridge';
import { copyToClipboard } from '@/lib/devtools';
import type { ModeTabSpec } from '@/lib/devtools/navigation';
import { projectFile } from './project';
import FieldList from './FieldList.vue';
import {
  blankProject,
  blankRequest,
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
const emit = defineEmits<{ dirty: [value: boolean] }>();
const slots = useSlots();
type Area = 'requests' | 'samples' | 'server';
const modes: ModeTabSpec<Area>[] = [
  { id: 'requests', label: 'Requests', icon: 'code', owner: 'api', description: 'Design a request' },
];
if (slots.samples)
  modes.push({ id: 'samples', label: 'Sample data', icon: 'table', owner: 'api', description: 'Create linked records' });
if (slots.server)
  modes.push({ id: 'server', label: 'Mock server', icon: 'play', owner: 'api', description: 'Test on this computer' });
const area = ref<Area>('requests');
const tabs = ['Query', 'Headers', 'Body', 'Variables', 'Code'] as const;
const tab = ref<(typeof tabs)[number]>('Query');
const language = ref<Language>('cURL');
const project = ref(blankProject());
const generation = ref(0);
const credentials: Secrets = reactive(new Map());
const selected = ref(0),
  environment = ref(0);
const request = computed(() => project.value.requests[selected.value]!);
const active = computed(() => project.value.environments[environment.value]!);
const ready = computed(() => prepare(request.value, active.value, credentials));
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
const discard = ref<'open' | 'new'>();
const title = ref<HTMLInputElement>();
async function replace(action: 'open' | 'new') {
  if (busy.value) return;
  if (dirty.value || credentials.size) {
    discard.value = action;
    return;
  }
  await apply(action);
}
async function apply(action: 'open' | 'new') {
  discard.value = undefined;
  await nextTick();
  busy.value = true;
  failure.value = '';
  try {
    let next = blankProject(),
      nextHandle = '';
    if (action === 'open') {
      const [picked] = await call('pickFiles', { many: false, kinds: ['file'], any: true });
      if (!picked) return;
      const source = (await call('apiStudio', { ask: { act: 'open', handle: picked.handle } })) as ApiProject;
      if (projectProblem(source)) {
        failure.value = 'This project contains a secret. Remove the value from the file before opening it.';
        return;
      }
      next = serializable(source);
      nextHandle = picked.handle;
    }
    await call('apiStudio', { ask: { act: 'stop' } });
    selected.value = 0;
    environment.value = 0;
    tab.value = 'Query';
    area.value = 'requests';
    credentials.clear();
    selectFile(nextHandle);
    project.value = next;
    baseline.value = file.value;
    generation.value++;
    status.value = action === 'open' ? 'Project opened.' : 'New project ready.';
  } catch {
    failure.value = 'Could not open this project. Check the file and try again.';
  } finally {
    busy.value = false;
  }
}
async function addRequest() {
  project.value.requests.push(blankRequest());
  selected.value = project.value.requests.length - 1;
  tab.value = 'Query';
  await nextTick();
  title.value?.select();
}
function removeRequest() {
  if (project.value.requests.length < 2) return;
  for (const field of [...request.value.headers, ...request.value.query]) credentials.delete(field);
  const old = selected.value;
  selected.value = Math.max(0, old - 1);
  project.value.requests.splice(old, 1);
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
}
function useServer(address: string) {
  request.value.address = address;
}
async function copyCode() {
  const result = await copyToClipboard(examples.value[language.value], true);
  status.value = result.ok
    ? 'Copied ' + language.value + ' without secret values.'
    : 'Clipboard unavailable. Select the code and copy it.';
}
onBeforeUnmount(() => {
  credentials.clear();
  void call('apiStudio', { ask: { act: 'stop' } }).catch(() => {});
});
</script>

<template>
  <section class="api-studio" aria-label="API project">
    <div class="line project">
      <label class="inline grow"
        >Project <input v-model="project.name" class="input" aria-label="Project name" autocomplete="off"
      /></label>
      <button type="button" class="btn" :disabled="busy" @click="replace('new')">New project</button>
      <button type="button" class="btn" :disabled="busy" @click="replace('open')">
        <AppIcon name="open" :size="16" />Open project
      </button>
      <button type="button" class="btn" :class="{ primary: !slots.send }" :disabled="busy" @click="save(false)">
        <AppIcon name="save" :size="16" />Save project
      </button>
      <button type="button" class="btn quiet" :disabled="busy" @click="save(true)">Export project</button>
    </div>
    <div class="line">
      <span class="local"><AppIcon name="lock" :size="16" />This computer only</span>
      <slot name="serverStatus" :key="generation" :project="project" />
      <span v-if="dirty" class="hint">Unsaved changes</span>
      <span class="hint" role="status">{{ busy ? 'Working…' : status }}</span>
    </div>
    <p v-if="failure" role="alert" class="problem">{{ failure }}</p>
    <ModeBar v-if="modes.length > 1" label="Project tools" :modes="modes" :active="area" @select="area = $event" />
    <div :key="generation" v-show="area === 'requests'" class="workspace" :class="{ split: slots.send }">
      <section class="editor" aria-label="Request editor">
        <div class="line">
          <label class="inline grow"
            >Request
            <select class="select" v-model="selected" aria-label="Request">
              <option v-for="(item, index) in project.requests" :key="index" :value="index">
                {{ item.name || 'Untitled' }} · {{ index + 1 }}
              </option>
            </select>
          </label>
          <button type="button" class="btn" @click="addRequest"><AppIcon name="plus" :size="16" />New request</button>
          <button
            type="button"
            class="btn quiet"
            :disabled="project.requests.length < 2"
            aria-label="Remove request"
            title="Remove request"
            @click="removeRequest"
          >
            <AppIcon name="trash" :size="16" />
          </button>
        </div>
        <div class="line">
          <input
            ref="title"
            v-model="request.name"
            class="input grow"
            aria-label="Request name"
            placeholder="Request name"
            autocomplete="off"
          />
          <label class="inline grow"
            >Environment
            <select v-model="environment" class="select" aria-label="Environment">
              <option v-for="(item, index) in project.environments" :key="index" :value="index">
                {{ item.name || 'Untitled' }}
              </option>
            </select>
          </label>
        </div>
        <div class="address">
          <select class="select method" aria-label="Method" v-model="request.method">
            <option v-for="method in methods" :key="method">{{ method }}</option>
          </select>
          <input
            class="input"
            v-model="request.address"
            aria-label="Address"
            placeholder="http://127.0.0.1:8080/"
            autocomplete="off"
            spellcheck="false"
          />
        </div>
        <p v-if="ready.missing.length" class="problem" role="status">
          Enter {{ ready.missing.join(', ') }} in Variables or the marked secret fields.
        </p>
        <p v-for="issue in ready.problems" :key="issue" class="problem" role="status">{{ issue }}</p>
        <div class="tabs" role="group" aria-label="Request sections">
          <button
            type="button"
            v-for="part in tabs"
            :key="part"
            class="btn quiet"
            :aria-pressed="tab === part"
            @click="tab = part"
          >
            {{ part }}
          </button>
        </div>
        <FieldList v-if="tab === 'Query'" :fields="request.query" label="Parameter" :secrets="credentials" />
        <FieldList v-if="tab === 'Headers'" :fields="request.headers" label="Header" :secrets="credentials" />
        <template v-if="tab === 'Body'">
          <label class="inline"
            >Body type
            <select class="select" aria-label="Body type" v-model="request.format">
              <option value="json">JSON</option>
              <option value="form">Form</option>
              <option value="text">Text</option>
            </select>
          </label>
          <textarea
            v-model="request.body"
            class="input body"
            aria-label="Request body"
            :placeholder="request.format === 'form' ? 'name=Alex&city=London' : 'Request body'"
            spellcheck="false"
            autocomplete="off"
          ></textarea>
          <span v-if="request.format === 'form'" class="hint">Enter URL-encoded name and value pairs separated by &amp;.</span>
        </template>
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
          <FieldList :fields="active.variables" label="Variable" :secrets="credentials" />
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
        <p v-else class="hint">
          Use <code v-pre>{{ name }}</code> for a variable. Keep passwords and tokens in secret variables.
        </p>
      </section>
      <aside v-if="slots.send" class="result" :key="selected" aria-label="Send and check">
        <slot
          name="send"
          :request="ready.request"
          :use-server="useServer"
          :path="project.routes.find((r) => r.method === 'GET')?.path ?? '/'"
          :missing="ready.missing"
          :problems="ready.problems"
          :secrets="ready.secrets"
          :curl="canCopy ? examples.cURL : ''"
        />
      </aside>
    </div>
    <section v-if="slots.samples" v-show="area === 'samples'" :key="'samples' + generation" aria-label="Sample data">
      <slot name="samples" :project="project" />
    </section>
    <section v-if="slots.server" v-show="area === 'server'" :key="'server' + generation" aria-label="Mock server">
      <slot name="server" :project="project" />
    </section>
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
    <ModalDialog v-if="discard" title="Discard this project’s changes?" @close="discard = undefined">
      <p>Unsaved edits and temporary secret values will be lost when you switch projects.</p>
      <div class="actions">
        <button class="btn danger" type="button" @click="apply(discard)">Discard changes</button>
        <button class="btn primary" type="button" autofocus @click="discard = undefined">Keep editing</button>
      </div>
    </ModalDialog>
  </section>
</template>

<style scoped>
.api-studio {
  container-type: inline-size;
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
  flex: 1 0 auto;
  overflow-wrap: anywhere;
}
.line,
.inline,
.tabs,
.address,
.local {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.line,
.tabs {
  flex-wrap: wrap;
}
.inline {
  font-size: 13px;
  color: var(--muted);
}
.grow {
  flex: 1 1 158px;
  min-width: 0;
}
.inline .input,
.inline .select,
.address .input {
  width: 0;
  flex: 1;
  min-width: 0;
  color: var(--ink);
}
.line > .select,
.inline:not(.grow) .select {
  width: auto;
}
.local {
  color: var(--tint-ink);
  background: var(--tint);
  font-size: 12px;
  font-weight: 600;
  border-radius: var(--r);
  padding: 4px 8px;
}
.workspace {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 12px;
  align-items: start;
  min-width: 0;
}
.editor {
  container-name: editor;
  container-type: inline-size;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  background: var(--panel);
  padding: 16px;
  gap: 12px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  min-width: 0;
}
.result {
  min-width: 0;
  overflow-wrap: anywhere;
}
.method {
  width: 110px;
  font-weight: 600;
  color: var(--tint-ink);
}
.problem {
  font-size: 13px;
  padding: 8px 12px;
  color: var(--warn);
  background: var(--warn-tint);
  border-radius: var(--r);
}
.tabs {
  gap: 4px;
  border-bottom: 1px solid var(--line);
  padding-bottom: 8px;
}
.tabs button[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
}
.body,
pre {
  min-height: 120px;
  max-width: 100%;
  font-family: var(--mono);
  font-size: 13px;
  line-height: 1.55;
}
.body {
  width: 100%;
  resize: vertical;
}
pre {
  background: var(--sunken);
  padding: 12px;
  border-radius: var(--r);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  margin: 0;
}
@container (min-width:760px) {
  .workspace.split {
    grid-template-columns: minmax(0, 1.22fr) minmax(0, 1fr);
  }
}
</style>
