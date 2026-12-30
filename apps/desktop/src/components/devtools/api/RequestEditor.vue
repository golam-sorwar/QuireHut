<script setup lang="ts">
import { computed, nextTick, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import { copyToClipboard } from '@/lib/devtools';
import { label } from '@/lib/shortcuts';
import BodyEditor from './BodyEditor.vue';
import CheckEditor from './CheckEditor.vue';
import FieldList from './FieldList.vue';
import SaveButton from './SaveButton.vue';
import SchemaHelp from './SchemaHelp.vue';
import SignIn from './SignIn.vue';
import VariableChips from './VariableChips.vue';
import VariableHints from './VariableHints.vue';
import { isCurl, pasteCurl } from './curl';
import { coverText } from './cover';
import { mock } from './mock';
import { languages, methods, omitCookies, readyRequest, snippets, type Language } from './request';
import { placeField } from './schema';
import { sections, useSession, type Section } from './session';
/** One request: its address and everything that is sent with it. */
defineProps<{ blocked: boolean; cancelled: boolean; destination: string; clean: boolean }>();
const emit = defineEmits<{ send: []; cancel: []; save: [] }>();
const pendingFormat = defineModel<string>('format', { required: true });
const session = useSession();
const {
  project,
  request,
  selected,
  active,
  folder,
  environmentId,
  credentials,
  uploads,
  ready,
  checks,
  tab,
  opened,
  unsaved,
  list,
  landing,
  sending,
  running,
  status,
  choose,
  closeTab,
  setFolder,
  useServer,
} = session;
const language = ref<Language>('cURL');
const examples = computed(() => snippets(ready.value.preview));
const canCopy = computed(() => !ready.value.blocked);
const focused = ref(false);
const addressParts = computed(() => request.value.address.split(/(\{\{[^{}]+\}\})/g));
const editor = useTemplateRef<HTMLElement>('editor'),
  address = useTemplateRef<HTMLInputElement>('address');
watch(landing, () => {
  if (!list.value || window.innerWidth < 960) address.value?.focus();
});
watch(
  tab,
  () => {
    editor.value?.querySelector('.section-tabs [aria-pressed="true"]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  },
  { flush: 'post' },
);
/** What each section holds: a number, a dot for something that has no number, or nothing. */
const marks = computed<Partial<Record<Section, string>>>(() => {
  const r = request.value,
    kept = checks.value.filter((c) => c.kind === 'capture').length;
  const number = (n: number) => (n ? String(n) : undefined);
  const dot = (on: unknown) => (on ? '' : undefined);
  const sign = readyRequest(project.value, selected.value).signIn;
  return {
    Query: number(r.query.length),
    Headers: number(r.headers.length) ?? dot(r[omitCookies]),
    Body: dot(r.body || r.variables || r.fields?.length || uploads.value.length),
    'Sign-in': dot(sign && sign.kind !== 'none'),
    Checks: number(checks.value.length - kept),
    'Before and after': number(kept),
    Notes: dot(r.description),
  };
});
const tabs = useTemplateRef<HTMLElement>('tabs');
const tabNames = computed(() =>
  opened.value.map((index) => {
    const item = project.value.requests[index];
    const name = coverText(item?.name || 'Untitled', session.known.value);
    return {
      index,
      name,
      label: `${index + 1} · ${item?.method} ${name}` + (unsaved(index) ? ' · Not saved' : ''),
      checked: index === selected.value,
      run: () => choose(index),
    };
  }),
);
async function focusTab() {
  await nextTick();
  (tabs.value?.querySelector<HTMLElement>('[aria-pressed="true"]') ?? address.value)?.focus();
}
function tabKeys(event: KeyboardEvent, index: number) {
  const at = opened.value.indexOf(index),
    length = opened.value.length;
  const to = { ArrowLeft: at - 1, ArrowRight: at + 1, Home: 0, End: length - 1 }[event.key];
  if (to === undefined || event.altKey || event.ctrlKey || event.metaKey) return;
  event.preventDefault();
  choose(opened.value[(to + length) % length]!);
  void focusTab();
}
function closeRequest(index: number) {
  closeTab(index);
  void focusTab();
}
watch(
  () => [selected.value, opened.value.length],
  () =>
    void nextTick(() =>
      tabs.value?.querySelector('[aria-pressed="true"]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' }),
    ),
);
function paste(event: ClipboardEvent) {
  const text = event.clipboardData?.getData('text/plain') ?? '';
  if (!isCurl(text)) return;
  event.preventDefault();
  void pasteCurl(session, text);
}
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
  setFormat(target);
}
function setFormat(target: string) {
  request.value.format = target;
  // A GraphQL question travels in the body, which GET does not have.
  if (target === 'graphql' && request.value.method === 'GET') request.value.method = 'POST';
}
function replaceBody() {
  for (const f of request.value.fields ?? []) credentials.delete(f);
  request.value.fields = undefined;
  request.value.variables = undefined;
  request.value.body = '';
  uploads.value.splice(0);
  setFormat(pendingFormat.value);
  pendingFormat.value = '';
}
const schema = ref(false);
const asking = computed(() => tab.value === 'Body' && request.value.format === 'graphql' && schema.value);
function insertField(text: string, group: string) {
  const body = editor.value?.querySelector<HTMLTextAreaElement>('textarea#api-body');
  if (!request.value.body.trim() || !body) {
    request.value.body = (group === 'Mutation' ? 'mutation' : 'query') + ' {\n  ' + text + '\n}\n';
    return;
  }
  const place = placeField(body.value, body.selectionStart, body.selectionEnd, text);
  body.focus();
  body.setRangeText(place.text + place.tail, place.from, place.to);
  // Right after the field, so that the next one follows it.
  body.selectionStart = body.selectionEnd = place.from + place.text.length;
  body.dispatchEvent(new Event('input', { bubbles: true }));
}
async function copyCode() {
  const result = await copyToClipboard(examples.value[language.value], true);
  status.value = result.ok
    ? 'Copied ' + language.value + ' without secret values.'
    : 'Clipboard unavailable. Select the code and copy it.';
}
</script>
<template>
  <section ref="editor" class="request-editor" aria-label="Request editor">
    <div v-if="opened.length > 1" class="tab-strip">
      <div ref="tabs" class="opened" role="group" aria-label="Open requests">
        <div v-for="{ index, name, label: title } in tabNames" :key="index" class="tab" :class="{ on: selected === index }">
          <button
            type="button"
            class="btn quiet"
            :aria-pressed="selected === index"
            :title="title"
            :tabindex="selected === index ? 0 : -1"
            @keydown="tabKeys($event, index)"
            @click="choose(index)"
            @click.middle="closeRequest(index)"
          >
            <b :data-method="project.requests[index]?.method">{{ project.requests[index]?.method }}</b><span class="clip">{{
              name
            }}</span
            ><i v-if="unsaved(index)" class="unsaved" role="img" aria-label="Not saved" />
          </button>
          <button
            type="button"
            class="btn quiet"
            title="Close request"
            :aria-label="'Close request ' + (index + 1)"
            @click="closeRequest(index)"
          >
            <AppIcon name="close" :size="14" />
          </button>
        </div>
      </div>
      <DropMenu label="List open requests" :items="tabNames"
        ><template #trigger>{{ opened.length }}</template></DropMenu
      >
    </div>
    <div class="address">
      <select class="select" aria-label="Method" v-model="request.method" :data-method="request.method">
        <option v-for="method in methods" :key="method">{{ method }}</option>
      </select>
      <div class="address-entry" :class="{ decorated: !focused && addressParts.length > 1 && !ready.blocked }">
        <input
          ref="address"
          class="input"
          v-model="request.address"
          aria-label="Address"
          placeholder="Enter an address or paste a cURL command"
          autocomplete="off"
          spellcheck="false"
          @paste="paste"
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
        :title="sending ? 'Cancel request' : destination + ' · ' + label('Mod+Enter')"
        :disabled="sending ? cancelled : blocked"
        @click="sending ? emit('cancel') : emit('send')"
      >
        <AppIcon :name="sending ? 'close' : 'play'" :size="15" />{{ sending ? 'Cancel' : 'Send' }}
      </button>
      <SaveButton :clean="clean" @save="emit('save')" />
    </div>

    <VariableChips />
    <p v-for="issue in ready.problems" :key="issue" class="problem" role="status">{{ issue }}</p>
    <div class="sections">
      <div class="section-tabs" role="group" aria-label="Request sections">
        <button
          type="button"
          v-for="part in sections"
          :key="part"
          class="btn quiet"
          :data-count="marks[part]"
          :aria-label="part"
          :title="marks[part] === undefined ? part : part + ' · ' + (marks[part] || 'Has content')"
          :aria-pressed="tab === part"
          @click="tab = part"
        >
          {{ part }}
        </button>
      </div>
      <div v-if="tab === 'Body'" class="kinds">
        <button
          v-if="request.format === 'graphql'"
          type="button"
          class="btn quiet schema-toggle"
          title="Show the fields of this server"
          :aria-pressed="schema"
          @click="schema = !schema"
        >
          <AppIcon name="book" :size="16" />Schema
        </button>
        <select class="select kind" aria-label="Body type" :value="request.format" @change="changeFormat">
          <option value="xml">XML</option>
          <option value="multipart">Multipart</option>
          <option value="file">File</option>
          <option value="json">JSON</option>
          <option value="form">Form</option>
          <option value="text">Text</option>
          <option value="graphql">GraphQL</option>
        </select>
      </div>
    </div>
    <div class="edit-body" :class="{ raw: tab === 'Body', asking }">
      <FieldList v-if="tab === 'Query'" :fields="request.query" label="Parameter" :secrets="credentials" />
      <template v-if="tab === 'Headers'">
        <label class="inline">
          <input type="checkbox" v-model="request[omitCookies]" :disabled="sending || running" />
          Omit session cookies
        </label>
        <p v-if="request[omitCookies]" class="hint">
          Until you close this project, sending or running this request leaves the cookie jar unchanged. A Cookie header you add
          still goes out.
        </p>
        <FieldList :fields="request.headers" label="Header" :secrets="credentials" />
      </template>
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
      <SchemaHelp v-if="asking" :key="selected" :blocked="blocked" @insert="insertField" />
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
      <div v-if="tab === 'Notes'" class="notes">
        <label>Request name<input v-model="request.name" class="input" autocomplete="off" /></label>
        <label
          >Folder path<input
            :value="folder.join(' / ')"
            class="input"
            aria-label="Folder path"
            placeholder="Users / New"
            autocomplete="off"
            @change="setFolder"
        /></label>
        <label class="wide"
          >Notes<textarea
            v-model="request.description"
            class="input"
            aria-label="Request description"
            placeholder="What this request is for"
            maxlength="16384"
            rows="6"
          ></textarea>
        </label>
      </div>
      <p v-if="(tab === 'Query' && !request.query.length) || (tab === 'Headers' && !request.headers.length)" class="hint">
        Use <code v-pre>{{ name }}</code> for a variable. Keep passwords and tokens in secret variables.
      </p>
    </div>
    <VariableHints v-if="editor" :within="editor" />
  </section>
  <ModalDialog v-if="pendingFormat" title="Change body type?" @close="pendingFormat = ''">
    <p>Changing this type clears the current body, variables and attachments. It leaves files on your computer untouched.</p>
    <div class="actions">
      <button class="btn" type="button" @click="replaceBody">Change body</button>
      <button class="btn" type="button" autofocus @click="pendingFormat = ''">Keep body</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.address,
.opened {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.request-editor {
  min-width: 0;
  display: flex;
  flex-direction: column;
  min-height: 0;
  container: editor / inline-size;
}
.tab-strip {
  display: flex;
  align-items: center;
  flex: none;
  border-bottom: 1px solid var(--line);
}
.opened {
  flex: 1;
  flex-wrap: nowrap;
  gap: 0;
  padding: 0 8px;
  overflow-x: auto;
  scrollbar-width: thin;
}
.tab {
  display: flex;
  flex: none;
  align-items: center;
  max-width: 220px;
  border-bottom: 2px solid transparent;
}
.tab.on {
  border-color: var(--api-accent);
}
.tab .btn {
  min-width: 0;
  min-height: 36px;
  padding: 0 8px;
  color: var(--muted);
  background: none;
  border: 0;
}
.tab .btn:first-child {
  gap: 8px;
}
.tab .btn:last-child {
  flex: none;
  min-width: 32px;
}
.tab.on .btn:first-child {
  color: var(--ink);
  font-weight: 600;
}
.tab b {
  font-size: 12px;
}
.unsaved {
  flex: none;
  width: 7px;
  height: 7px;
  background: var(--warn);
  border-radius: 50%;
}
.notes {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
  gap: 12px;
}
.notes label {
  display: grid;
  gap: 4px;
  min-width: 0;
  color: var(--muted);
  font-size: 12px;
}
.notes .input {
  width: 100%;
  color: var(--ink);
}
.notes .wide {
  grid-column: 1 / -1;
}
.notes textarea {
  min-height: 88px;
  line-height: 1.5;
  resize: vertical;
}
.address {
  flex: none;
  padding: 12px 16px 8px;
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
.address .btn.primary {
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
  padding: 2px 8px;
  margin-right: 8px;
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
  padding: 4px 24px 4px 4px;
  border: 0;
  color: var(--tint-ink);
}
.kinds {
  display: flex;
  align-items: center;
  margin-left: auto;
  padding-right: 16px;
}
/* The kind of body goes to a line of its own before a section does. */
.sections {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  border-bottom: 1px solid var(--line);
}
.sections .section-tabs {
  flex: 0 1 auto;
  flex-wrap: nowrap;
  min-width: 0;
  overflow-x: auto;
  border: 0;
}
/* With room for one line the sections share it, so that their marks never push the last one down. */
@container editor (min-width: 500px) {
  .sections .section-tabs {
    flex-grow: 1;
    justify-content: space-between;
    gap: 0 4px;
    max-width: 560px;
  }
}
@container editor (min-width: 560px) {
  .edit-body.asking {
    flex-direction: row;
    gap: 0;
    overflow: hidden;
  }
  .asking > :deep(*) {
    flex: 1 1 0;
    overflow: auto;
  }
  .asking > :deep(.schema) {
    flex: 0 0 45%;
    max-height: none;
    border-top: 0;
    border-left: 1px solid var(--line);
  }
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
  min-height: 0;
  padding: 12px 16px;
  overflow: auto;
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
@container editor (max-width: 480px) {
  .address .select {
    width: 84px;
  }
  .address .btn svg {
    display: none;
  }
  .address .btn {
    padding: 8px;
  }
  .address .btn.primary {
    min-width: 60px;
  }
  .address {
    padding-inline: 8px;
    gap: 8px;
  }
}
</style>
