<script setup lang="ts">
import { computed, ref, shallowRef } from 'vue';
import type { ApiRequest } from '@/bindings/ApiRequest';
import { call, asError } from '@/lib/bridge';
import { bytes, explain } from '@/lib/format';
import { openReviewedTable, notify } from '@/lib/store';
import { defaults, format, parse } from '@/lib/studio/document';
import { asTable, checkField } from './response';
import { mock, refresh } from './mock';
const props = defineProps<{
  request: ApiRequest;
  missing: string[];
  problems: string[];
  secrets: string[];
  curl: string;
  useServer: (address: string) => void;
  path: string;
}>();
const emit = defineEmits<{ json: [body: string] }>();
interface Reply {
  status: number;
  elapsed: number;
  bytes: number;
  body: string;
  headers: [string, string][];
}
const response = shallowRef<Reply | null>(null),
  problem = ref(''),
  busy = ref(false);
const expected = ref(200),
  field = ref(''),
  value = ref('');
const doc = computed(() => {
  try {
    return response.value ? parse(response.value.body) : null;
  } catch {
    return null;
  }
});
const pretty = computed(() => {
  try {
    if (doc.value) return format(doc.value, defaults);
  } catch {
    /* Show unformatted text if indentation would exceed the display limit. */
  }
  return response.value?.body ?? '';
});
const table = computed(() => asTable(doc.value));
const fieldsMatch = computed(() => doc.value && checkField(doc.value.root, field.value, value.value));
async function send() {
  if (busy.value || props.missing.length || props.problems.length) return;
  busy.value = true;
  response.value = null;
  problem.value = '';
  try {
    response.value = (await call('apiStudio', { ask: { act: 'send', request: props.request, secrets: props.secrets } })) as Reply;
  } catch (e) {
    problem.value = explain(asError(e)).title;
  } finally {
    busy.value = false;
    if (mock.port) void refresh().catch(() => {});
  }
}
async function copy() {
  try {
    await navigator.clipboard.writeText(props.curl);
    notify('Copied cURL', 'Secret values were left out.');
  } catch {
    problem.value = 'Couldn’t copy the request. Select the text under Code instead.';
  }
}
</script>
<template>
  <div class="reply">
    <div class="row wrap">
      <button type="button" class="btn primary" :disabled="busy || !!missing.length || !!problems.length" @click="send">
        {{ busy ? 'Sending…' : 'Send request' }}
      </button>
      <button v-if="mock.port" type="button" class="btn" @click="useServer('http://127.0.0.1:' + mock.port + path)">
        Use server address
      </button>
    </div>
    <div v-if="problem" role="alert">
      {{ problem }} <button type="button" v-if="curl" class="btn" @click="copy">Copy as cURL</button>
    </div>
    <div class="row wrap">
      <label>Expected status<input type="number" min="100" max="599" class="input" v-model.number="expected" /></label>
      <label>Field<input class="input" placeholder="0.id" v-model="field" /></label>
      <label>Expected value<input class="input" v-model="value" /></label>
    </div>
    <template v-if="response">
      <div role="status" class="row wrap">
        <strong>{{ response.status }}</strong><span>{{ response.elapsed }} ms · {{ bytes(response.bytes) }}</span>
        <span>{{ response.status === expected ? 'Status matches' : 'Check the status' }}</span>
        <span v-if="field.trim()">{{ fieldsMatch ? 'Field matches' : 'Check the field' }}</span>
      </div>
      <details>
        <summary>Response headers</summary>
        <dl>
          <template v-for="([key, v], i) of response.headers" :key="i"
            ><dt>{{ key }}</dt>
            <dd>{{ v }}</dd></template
          >
        </dl>
      </details>
      <div v-if="doc" class="row wrap">
        <button type="button" class="btn" v-if="table" @click="openReviewedTable(table, undefined, true)">Open as table</button>
        <button type="button" class="btn" @click="emit('json', response.body)">Open in JSON Studio</button>
      </div>
      <pre class="scroll selectable" aria-label="Response body">{{ pretty || 'Empty response' }}</pre>
    </template>
    <p v-else-if="!problem && !busy" class="muted">Send a request to a local server to see its response here.</p>
  </div>
</template>
<style scoped>
.reply {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 12px;
  min-width: 0;
  font-size: 13px;
  overflow-wrap: anywhere;
}
label {
  display: grid;
  gap: 4px;
  flex: 1 1 92px;
  min-width: 0;
}
input {
  width: 100%;
  min-width: 0;
}
pre {
  margin: 0;
  white-space: pre-wrap;
  min-height: 120px;
  max-height: 44vh;
  background: var(--sunken);
  border-radius: 9px;
  padding: 12px;
}
summary {
  cursor: pointer;
}
dt {
  font-weight: 600;
}
dd {
  margin: 0 0 8px;
}
</style>
