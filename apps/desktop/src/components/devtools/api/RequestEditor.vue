<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { copyToClipboard } from '@/lib/devtools';
import BodyEditor from './BodyEditor.vue';
import CheckEditor from './CheckEditor.vue';
import EnvironmentEditor from './EnvironmentEditor.vue';
import FieldList from './FieldList.vue';
import SignIn from './SignIn.vue';
import { mock } from './mock';
import { languages, methods, snippets, type Language } from './request';
import { sections, useSession } from './session';
/** One request: its address and everything that is sent with it. */
defineProps<{ blocked: boolean; cancelled: boolean; destination: string }>();
const emit = defineEmits<{ send: []; cancel: [] }>();
const pendingFormat = defineModel<string>('format', { required: true });
const {
  project,
  request,
  selected,
  active,
  environmentId,
  credentials,
  uploads,
  ready,
  checks,
  tab,
  opened,
  sending,
  status,
  choose,
  closeTab,
  section,
  useServer,
} = useSession();
const language = ref<Language>('cURL');
const examples = computed(() => snippets(ready.value.preview));
const canCopy = computed(() => !ready.value.blocked);
const focused = ref(false);
const addressParts = computed(() => request.value.address.split(/(\{\{[^{}]+\}\})/g));
const capture = computed(() => checks.value.find((c) => c.kind === 'capture'));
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
async function copyCode() {
  const result = await copyToClipboard(examples.value[language.value], true);
  status.value = result.ok
    ? 'Copied ' + language.value + ' without secret values.'
    : 'Clipboard unavailable. Select the code and copy it.';
}
</script>
<template>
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
        :disabled="sending ? cancelled : blocked"
        @click="sending ? emit('cancel') : emit('send')"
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
        v-for="part in sections.filter((x) => x !== 'Variables')"
        :key="part"
        class="btn quiet"
        :aria-pressed="tab === part"
        @click="tab = part"
      >
        {{ part }}
      </button>
      <select v-if="tab === 'Body'" class="select kind" aria-label="Body type" :value="request.format" @change="changeFormat">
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
      <EnvironmentEditor v-if="tab === 'Variables'" />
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
  <ModalDialog v-if="pendingFormat" title="Change body type?" @close="pendingFormat = ''">
    <p>Changing this type clears the current body, variables and attachments. It leaves files on your computer untouched.</p>
    <div class="actions">
      <button class="btn" type="button" @click="replaceBody">Change body</button>
      <button class="btn" type="button" autofocus @click="pendingFormat = ''">Keep body</button>
    </div>
  </ModalDialog>
</template>
<style scoped src="./parts.css"></style>
<style scoped>
.address,
.opened,
.after span {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.request-editor {
  min-width: 0;
  display: flex;
  flex-direction: column;
  container: editor / inline-size;
  overflow: auto;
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
@media (max-width: 1099px) {
  .request-editor {
    flex: 0 0 auto;
    min-height: 240px;
    overflow: visible;
  }
  .edit-body {
    min-height: 90px;
  }
  .after {
    padding: 8px 14px;
  }
  .edit-body.raw .body-code {
    min-height: 154px;
  }
}
@container editor (max-width: 420px) {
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
</style>
