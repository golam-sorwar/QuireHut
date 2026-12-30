<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, watch } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { copyToClipboard } from '@/lib/devtools';
import type { ApiProject } from '@/bindings/ApiProject';
import { exportCollection, formats, type Collection, type Format } from './collection';
import { compareImport, applyUpdates as applyReviewed, type ImportUpdate } from './importReview';
import { projectProblem, type Secrets } from './request';
const props = defineProps<{
  project: ApiProject;
  environment: number;
  mode: 'import' | 'guide';
  credentials: Secrets | readonly string[];
  append?: (project: ApiProject) => string | undefined;
}>();
const emit = defineEmits<{ close: []; import: [data: Collection] }>();
const input = ref(''),
  kind = ref<Format>('Markdown'),
  problem = ref(''),
  status = ref(''),
  busy = ref(false);
const incoming = shallowRef<Collection>();
const reviewTitle = ref<HTMLElement>();
const comparing = ref(false);
const comparison = computed(() =>
  comparing.value && incoming.value ? compareImport(props.project, incoming.value.project) : undefined,
);
// Each confirmed change is applied on its own. Nothing updates without its own choice.
const chosen = ref(new Set<number>());
watch(comparing, () => {
  chosen.value = new Set();
});
async function applyChosen() {
  const source = incoming.value?.project;
  const picks = [...chosen.value]
    .map((i) => comparison.value?.rows[i]?.update)
    .filter((update): update is ImportUpdate => !!update);
  chosen.value = new Set();
  const count = source ? applyReviewed(props.project, source, picks) : 0;
  status.value = count
    ? `Updated ${count} ${count === 1 ? 'request' : 'requests'} from the import. Their checks and other settings stayed.`
    : '';
  problem.value = projectProblem(props.project, props.credentials) ?? '';
}

async function compare(show: boolean) {
  problem.value = show ? projectProblem(props.project, props.credentials) : '';
  if (problem.value) return;
  comparing.value = show;
  await nextTick();
  reviewTitle.value?.focus();
}

const guide = computed(() => ['Markdown', 'HTML', 'PDF'].includes(kind.value));
const selected = ref(new Set(props.project.requests.keys()));
const all = computed(() => selected.value.size === props.project.requests.length);
const blocked = computed(() => projectProblem(props.project, props.credentials));
watch([kind, selected], () => {
  status.value = '';
  problem.value = '';
});
const output = computed(() => {
  if (props.mode === 'import' || blocked.value) return '';
  try {
    return exportCollection(props.project, kind.value, props.environment, selected.value);
  } catch {
    return '';
  }
});

async function review(fromFile: boolean) {
  if (busy.value) return;
  busy.value = true;
  problem.value = '';
  incoming.value = undefined;
  let secretText = input.value;
  input.value = '';
  try {
    const handles: string[] = [];
    if (fromFile) {
      const [file] = await call('pickFiles', { many: false, kinds: ['file'], any: true });
      if (!file) return;
      if (file.error || file.bytes > 2 << 20) throw Error();
      handles.push(file.handle);
    } else if (secretText.length > 2 << 20) throw Error();
    const data = (await call('runTool', {
      kind: 'api.import',
      handles,
      params: fromFile ? {} : { text: secretText },
    })) as Collection;
    if (!data.project.requests.length || projectProblem(data.project, props.credentials)) throw Error();
    incoming.value = data;
    await nextTick();
    reviewTitle.value?.focus();
  } catch {
    problem.value =
      'Could not read the requests. Check for duplicate keys, unsafe addresses or unsupported options. Use one cURL request or a supported collection up to 2 MiB.';
  } finally {
    secretText = '';
    busy.value = false;
  }
}

async function save() {
  const content = output.value;
  if (!content || busy.value) return;
  busy.value = true;
  problem.value = '';
  const pdf = kind.value === 'PDF';
  try {
    const grant = await call('pickSave', { name: 'API' + formats[kind.value] });
    if (!grant) return;
    const result = (await call('runTool', {
      kind: pdf ? 'api.guide' : 'devtools.save',
      handles: [],
      saveGrant: grant.grant,
      params: pdf ? { text: content } : { tool: 'text', content },
    })) as { warnings?: number };
    status.value = result?.warnings
      ? 'Saved the guide with layout changes. Check the PDF before sharing.'
      : 'Saved without secret values.';
  } catch {
    problem.value = 'Could not save this file. Choose a new name and keep the output under ' + (pdf ? '2' : '8') + ' MiB.';
  } finally {
    busy.value = false;
  }
}
async function copy() {
  status.value = (await copyToClipboard(output.value, true)).ok ? 'Copied without secret values.' : 'Select the text to copy it.';
}
</script>
<template>
  <ModalDialog :title="mode === 'import' ? 'Import requests' : 'API guide and exports'" @close="emit('close')">
    <div class="stack">
      <template v-if="mode === 'import'">
        <template v-if="incoming">
          <strong tabindex="-1" ref="reviewTitle">
            {{ incoming.project.name }} ·
            <template v-if="comparison">Compared with {{ project.name }}</template>
            <template v-else>
              {{ incoming.project.requests.length }} {{ incoming.project.requests.length === 1 ? 'request' : 'requests' }}
            </template>
          </strong>
          <template v-if="comparison">
            <p>
              {{ comparison.matches }} {{ comparison.matches === 1 ? 'match' : 'matches' }} ·
              {{ comparison.additions.requests.length }}
              {{ comparison.additions.requests.length === 1 ? 'addition' : 'additions' }} · {{ comparison.conflicts }}
              {{ comparison.conflicts === 1 ? 'conflict' : 'conflicts' }} · {{ comparison.omissions }}
              {{ comparison.omissions === 1 ? 'omission' : 'omissions' }}
            </p>
            <p class="hint">
              This compares requests, not schemas or responses. Each method and path is paired once. Repeated pairs or differences
              in request details or checks are conflicts.
            </p>
            <div class="scroll preview" tabindex="0" role="region" aria-label="Request comparison">
              <ul>
                <li v-for="(row, i) in comparison.rows" :key="i">
                  <b>{{ row.kind }}</b> · {{ row.title }}
                  <span class="hint"
                    ><template v-if="row.path">{{ row.path }} · </template>{{ row.detail }}</span
                  >
                  <label v-if="row.update" class="pick">
                    <input
                      type="checkbox"
                      v-model="chosen"
                      :value="i"
                      :aria-label="'Use imported ' + row.update.parts.join(' and ') + ' for request ' + (row.update.at + 1)"
                    />
                    Update request {{ row.update.at + 1 }}: {{ row.update.parts.join(', ') }}
                  </label>
                </li>
              </ul>
            </div>
            <p class="hint">
              Your edits, checks and sign-in stay unchanged. Nothing is deleted or sent. A conflict can take the imported address
              or headers one choice at a time, and keeps its checks.
              <template v-if="append && comparison.additions.requests.length">
                You can add the new requests and their checks in a separate folder. Set variables before sending.
              </template>
            </p>
          </template>
          <div v-else class="scroll preview" tabindex="0" role="region" aria-label="Requests to import">
            <ol>
              <li v-for="(r, i) in incoming.project.requests" :key="i">
                <b>{{ r.method }}</b> {{ [...(incoming.project.folders?.[i] ?? []), r.name].join(' / ') }}
                <span class="hint"
                  >{{ incoming.project.checks?.[i]?.length || 0 }}
                  {{ incoming.project.checks?.[i]?.length === 1 ? 'check' : 'checks' }}</span
                >
              </li>
            </ol>
          </div>
          <p>
            {{ incoming.omitted }} secret {{ incoming.omitted === 1 ? 'value' : 'values' }} left out ·
            {{ incoming.skippedScripts }} script {{ incoming.skippedScripts === 1 ? 'line' : 'lines' }} skipped
          </p>
          <details v-if="incoming.skipped?.length">
            <summary>Show skipped steps</summary>
            <ul class="scroll preview" tabindex="0">
              <li v-for="(step, i) of incoming.skipped" :key="i">{{ step }}</li>
            </ul>
            <p v-if="incoming.skippedScripts > incoming.skipped.length" class="hint">
              Only the first {{ incoming.skipped.length }} locations are listed.
            </p>
          </details>
          <ul v-if="incoming.warnings.length" class="warnings">
            <li v-for="warning in incoming.warnings" :key="warning">{{ warning }}</li>
          </ul>
          <button v-if="!comparison" type="button" class="btn" @click="compare(true)">Compare with this project</button>
          <p v-if="append && !comparison" class="hint">
            Add to this project keeps your work. It adds the requests and checks in a new folder, without importing environments.
            Set variables before sending.
          </p>
          <p v-if="!comparison" class="hint">
            Import requests replaces the current project. Review the requests and enter secret values again before sending.
          </p>
        </template>
        <template v-else>
          <p class="hint">Choose a Postman 2.1, Insomnia, OpenAPI 3 JSON or YAML, HAR or cURL file. Scripts never run.</p>
          <button class="btn" type="button" @click="review(true)" :disabled="busy">Choose collection file</button>
          <label
            >Or paste cURL or a collection
            <textarea
              class="input private"
              v-model="input"
              aria-label="Collection text"
              placeholder="Pasted text stays hidden"
              autocomplete="off"
              spellcheck="false"
              :disabled="busy"
              @copy.prevent
              @cut.prevent
            ></textarea>
          </label>
        </template>
      </template>
      <template v-else>
        <select class="select" aria-label="Export format" v-model="kind" :disabled="busy">
          <option v-for="(_, name) in formats" :key="name">{{ name }}</option>
        </select>
        <fieldset v-if="guide && !blocked" class="requests" :disabled="busy">
          <legend>Requests in guide</legend>
          <label>
            <input
              type="checkbox"
              :checked="all"
              :indeterminate="!all && selected.size > 0"
              @change="selected = all ? new Set<number>() : new Set(project.requests.keys())"
            />
            All requests
            <span class="hint" aria-live="polite">{{ selected.size }} of {{ project.requests.length }} selected</span>
          </label>
          <div class="scroll">
            <label v-for="(request, i) in project.requests" :key="i">
              <input type="checkbox" v-model="selected" :value="i" />
              {{ i + 1 }}. {{ request.method }} {{ [...(project.folders?.[i] ?? []), request.name].join(' / ') }}
            </label>
          </div>
        </fieldset>
        <p v-else-if="!guide" class="hint">This format exports all requests.</p>
        <p class="hint">
          Secret values and file attachments stay out of exports. Review sign-in and checks in the receiving tool.
        </p>
        <p class="hint" v-if="kind === 'PDF'">Review the Markdown source before saving as a PDF.</p>
        <textarea class="input" :class="{ guide }" readonly :value="output" aria-label="Export text"></textarea>
        <p v-if="blocked" role="alert">{{ blocked }}</p>
        <p v-else-if="guide && !selected.size" role="alert">Choose at least one request for the guide.</p>
        <p v-else-if="!output" role="alert">
          Remove secrets first. OpenAPI also needs a different method and path for each request.
        </p>
      </template>
      <p role="alert" v-if="problem">{{ problem }}</p>
      <p role="status" v-if="status">{{ status }}</p>
      <div class="actions">
        <button class="btn" type="button" @click="emit('close')">{{ comparison ? 'Cancel' : 'Close' }}</button>
        <template v-if="comparison">
          <button class="btn" type="button" @click="compare(false)">Back to import</button>
          <button v-if="chosen.size" class="btn" type="button" @click="applyChosen">
            Update {{ chosen.size }} chosen {{ chosen.size === 1 ? 'request' : 'requests' }}
          </button>
          <button
            v-if="append && comparison.additions.requests.length"
            class="btn"
            type="button"
            @click="problem = append(comparison.additions) ?? ''"
          >
            Add new requests
          </button>
        </template>
        <template v-else-if="mode === 'import'">
          <template v-if="incoming">
            <button class="btn" type="button" @click="incoming = undefined">Choose again</button>
            <button v-if="append" class="btn" type="button" @click="problem = append(incoming.project) ?? ''">
              Add to this project
            </button>
            <button class="btn" type="button" @click="emit('import', incoming)">Import requests</button>
          </template>
          <button v-else class="btn" type="button" @click="review(false)" :disabled="busy || !input.trim()">Review import</button>
        </template>
        <template v-else>
          <button v-if="kind !== 'PDF'" class="btn" type="button" @click="copy" :disabled="!output">Copy text</button>
          <button class="btn" type="button" @click="save" :disabled="busy || !output">Save file</button>
        </template>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
textarea.input {
  width: 100%;
  height: min(32vh, 260px);
  font: 13px/1.6 var(--mono);
  resize: vertical;
  white-space: pre;
}
textarea.private {
  -webkit-text-security: disc;
  height: 108px;
  margin-top: 8px;
}
textarea.guide {
  height: min(22vh, 200px);
}
.requests {
  margin: 0;
  padding: 0;
  border: 0;
  min-width: 0;
}
.requests label {
  display: flex;
  gap: 8px;
  align-items: center;
  padding-block: 4px;
  overflow-wrap: anywhere;
}
.requests .scroll {
  max-height: min(15vh, 144px);
  border-block: 1px solid var(--line);
}
.preview {
  max-height: min(28vh, 240px);
  border-block: 1px solid var(--line);
  overflow-wrap: anywhere;
}
strong {
  overflow-wrap: anywhere;
}
.preview li,
.warnings li {
  margin-block: 4px;
}
.pick {
  display: flex;
  align-items: center;
  gap: 4px;
  margin-top: 2px;
  font-size: 12px;
}
.preview .hint {
  display: block;
}
.warnings {
  color: var(--warn);
  padding-left: 24px;
  margin: 0;
}
.actions {
  flex-wrap: wrap;
}
</style>
