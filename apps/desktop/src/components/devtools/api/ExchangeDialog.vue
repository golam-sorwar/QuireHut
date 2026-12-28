<script setup lang="ts">
import { computed, nextTick, ref, shallowRef } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { copyToClipboard } from '@/lib/devtools';
import type { ApiProject } from '@/bindings/ApiProject';
import { exportCollection, formats, type Collection, type Format } from './collection';
import { projectProblem, type Secrets } from './request';
const props = defineProps<{
  project: ApiProject;
  environment: number;
  mode: 'import' | 'guide';
  credentials: Secrets | readonly string[];
}>();
const emit = defineEmits<{ close: []; import: [data: Collection] }>();
const input = ref(''),
  kind = ref<Format>('Markdown'),
  problem = ref(''),
  status = ref(''),
  busy = ref(false);
const incoming = shallowRef<Collection>();
const reviewTitle = ref<HTMLElement>();
const output = computed(() => {
  if (props.mode === 'import' || projectProblem(props.project, props.credentials)) return '';
  try {
    return exportCollection(props.project, kind.value, props.environment);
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
          <strong tabindex="-1" ref="reviewTitle"
            >{{ incoming.project.name }} · {{ incoming.project.requests.length }}
            {{ incoming.project.requests.length === 1 ? 'request' : 'requests' }}</strong
          >
          <div class="scroll preview" tabindex="0" role="region" aria-label="Requests to import">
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
          <p class="hint">
            Importing replaces the current project. Review the requests and enter secret values again before sending.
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
        <select
          class="select"
          aria-label="Export format"
          v-model="kind"
          :disabled="busy"
          @change="
            status = '';
            problem = '';
          "
        >
          <option v-for="(_, name) in formats" :key="name">{{ name }}</option>
        </select>
        <p class="hint">
          Secret values and file attachments stay out of exports. Review sign-in and checks in the receiving tool.
        </p>
        <p class="hint" v-if="kind === 'PDF'">Review the Markdown source before saving as a PDF.</p>
        <textarea class="input" readonly :value="output" aria-label="Export text"></textarea>
        <p v-if="!output" role="alert">Remove secrets first. OpenAPI also needs a different method and path for each request.</p>
      </template>
      <p role="alert" v-if="problem">{{ problem }}</p>
      <p role="status" v-if="status">{{ status }}</p>
      <div class="actions">
        <button class="btn" type="button" @click="emit('close')">Close</button>
        <template v-if="mode === 'import'">
          <template v-if="incoming">
            <button class="btn" type="button" @click="incoming = undefined">Choose again</button>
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
.preview {
  max-height: min(28vh, 240px);
  border-block: 1px solid var(--line);
  overflow-wrap: anywhere;
}
.preview li,
.warnings li {
  margin-block: 5px;
}
.preview .hint {
  display: block;
}
.warnings {
  color: var(--warn);
  padding-left: 22px;
  margin: 0;
}
.actions {
  flex-wrap: wrap;
}
</style>
