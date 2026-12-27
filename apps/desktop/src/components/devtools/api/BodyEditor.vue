<script lang="ts">
// Keep display names with the session-only handles when switching between request tabs.
const attachments = new WeakMap<object, { name: string; bytes: number }>();
</script>
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, toRaw, watch } from 'vue';
import type { ApiField } from '@/bindings/ApiField';
import type { ApiRequest } from '@/bindings/ApiRequest';
import type { ApiUpload } from '@/bindings/ApiUpload';
import StudioEditor from '@/components/studio/StudioEditor.vue';
import { call } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import FieldList from './FieldList.vue';
import type { Secrets } from './request';

const props = defineProps<{
  request: ApiRequest;
  credentials: Secrets;
  uploads: ApiUpload[];
  externalType?: boolean;
  missing?: string[];
}>();
const formats = {
  json: 'JSON',
  form: 'Form',
  multipart: 'Multipart',
  file: 'File',
  text: 'Text',
  xml: 'XML',
  graphql: 'GraphQL',
};
const files = computed(() => ['file', 'multipart'].includes(props.request.format));
const legacy = computed(() => props.request.format === 'form' && !props.request.fields?.length && !!props.request.body);
const pending = ref(false),
  failure = ref('');
const blank = ref<ApiField[]>([]);
const fields = computed(() => props.request.fields ?? blank.value);
// Showing a saved request must not change its project data.
watch(
  blank,
  (value) => {
    if (value.length && !props.request.fields) props.request.fields = value;
  },
  { deep: true },
);
let generation = 0;
onBeforeUnmount(() => generation++);
watch(
  () => props.request,
  () => {
    generation++;
    blank.value = [];
    pending.value = false;
    failure.value = '';
  },
);
watch(
  () => props.request.format,
  (_, before) => {
    generation++;
    pending.value = false;
    failure.value = '';
    if (['file', 'multipart'].includes(before)) props.uploads.splice(0);
  },
);
function duration(event: Event) {
  const input = event.target as HTMLInputElement;
  if (input.validity.valid && input.value !== '') props.request.timeout = input.valueAsNumber;
  else if (event.type === 'change') input.value = String(props.request.timeout ?? 35);
}
function details(upload: ApiUpload) {
  return attachments.get(toRaw(upload));
}
async function attach() {
  const current = ++generation;
  pending.value = true;
  failure.value = '';
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['file'], any: true });
    if (!file || current !== generation) return;
    if (!file.handle) throw new Error();
    const prior = props.request.format === 'file' ? [] : props.uploads;
    const size = prior.reduce((sum, item) => sum + (details(item)?.bytes ?? 0), file.bytes);
    if (prior.length >= 100 || size > 100 * 1024 * 1024) {
      failure.value = 'The selection is too large. Choose up to 100 files totalling at most 100 MiB.';
      return;
    }
    const upload = { field: 'file', handle: file.handle };
    attachments.set(upload, { name: file.name, bytes: file.bytes });
    if (props.request.format === 'file') props.uploads.splice(0);
    props.uploads.push(upload);
  } catch {
    if (current === generation) failure.value = 'Couldn’t attach this file. Check access and choose it again.';
  } finally {
    if (current === generation) pending.value = false;
  }
}
</script>
<template>
  <div class="body-editor">
    <select v-if="!externalType" class="select" aria-label="Body type" v-model="request.format">
      <option v-for="(label, value) in formats" :key="value" :value="value">{{ label }}</option>
    </select>
    <div v-if="files || (request.format === 'form' && !legacy)" class="form">
      <FieldList v-if="request.format !== 'file'" :fields="fields" label="Field" :secrets="credentials" />
      <template v-if="files">
        <div class="attachment" v-for="(item, index) in uploads" :key="index">
          <input
            v-if="request.format === 'multipart'"
            class="input"
            v-model="item.field"
            :aria-label="'File field ' + (index + 1)"
            autocomplete="off"
            spellcheck="false"
          />
          <span
            >{{ details(item)?.name ?? 'Attached file' }}
            <small v-if="details(item)">{{ bytes(details(item)!.bytes) }}</small></span
          >
          <button type="button" class="btn quiet" :aria-label="'Remove file ' + (index + 1)" @click="uploads.splice(index, 1)">
            Remove
          </button>
        </div>
        <div class="row wrap">
          <button type="button" class="btn" aria-label="Attach file" :disabled="pending" @click="attach">
            {{ request.format === 'file' && uploads.length ? 'Replace file' : 'Attach file' }}
          </button>
          <span class="hint">Up to 100 MiB. Choose files again after reopening the project.</span>
        </div>
        <p role="alert" v-if="failure">{{ failure }}</p>
      </template>
    </div>
    <template v-else>
      <StudioEditor
        id="api-body"
        class="body-code"
        label="Request body"
        :text="request.body"
        :missing-variables="missing ?? []"
        :wrap="false"
        @change="request.body = $event"
      />
      <label v-if="request.format === 'graphql'" class="variables hint"
        >GraphQL variables
        <textarea
          class="input"
          v-model="request.variables"
          aria-label="GraphQL variables"
          spellcheck="false"
          placeholder="{}"
        ></textarea>
      </label>
      <span v-if="legacy" class="hint variables">This form uses URL-encoded text. Clear it to start a field table.</span>
    </template>
    <label class="wait hint"
      >Wait up to
      <input
        class="input"
        type="number"
        min="1"
        max="300"
        step="1"
        required
        aria-label="Wait limit in seconds"
        :value="request.timeout ?? 35"
        @input="duration"
        @change="duration"
      />seconds
    </label>
  </div>
</template>
<style scoped>
.body-editor {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
}
.body-code {
  --size: 13px;
  min-height: 154px;
  flex: 1;
}
.body-code :deep(.current) {
  background: transparent;
}
.body-code :deep(textarea:focus-visible) {
  outline: 2px solid var(--api-accent);
  outline-offset: -2px;
}
.form,
.variables {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  padding: 12px;
}
.variables textarea {
  resize: vertical;
  font-family: var(--mono);
}
.attachment,
.wait {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.wait {
  padding: 8px 12px;
  margin: 0;
}
.wait input {
  width: 5rem;
}
.attachment input,
.attachment span {
  flex: 1 1 98px;
  min-width: 0;
  overflow-wrap: anywhere;
}
.wrap {
  flex-wrap: wrap;
}
</style>
