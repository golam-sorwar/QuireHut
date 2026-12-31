<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, defineAsyncComponent } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OfficePreview } from '@/bindings/OfficePreview';
import type { HistoryItem } from '@/bindings/HistoryItem';
import AppIcon from '@/components/AppIcon.vue';
import StudioScene from '@/components/work/StudioScene.vue';
import { activeId, closeTab, active } from '@/lib/store';
import FileThumb from '@/components/FileThumb.vue';
import PdfEditor from './PdfEditor.vue';
import { asError, call } from '@/lib/bridge';
import { explain, note } from '@/lib/format';
import { forget } from '@/lib/tiles';
import { history, notify, openFiles, refreshHistory, reopen, report, settings, type Tab } from '@/lib/store';
import { documents, isDocument } from '@/documents/kinds';
import { incoming } from '@/words/inbox';
import { usePlace } from '@/notes/jump';
import { templates, type Template } from '@/words/templates';
import { forget as forgetKept, fresh, readShelf, shelf as kept, shelfProblem, type Kept } from '@/words/shelf';
import ModalDialog from '@/components/ModalDialog.vue';
import ImportText from '@/words/ImportText.vue';
import Shown from '@/words/Shown.vue';
import { rememberCover, covers } from '@/documents/preview';

const props = defineProps<{ files: OpenedFile[]; id: string }>();
const WordReview = defineAsyncComponent(() => import('@/words/WordReview.vue'));
const sent = shallowRef(incoming.get(props.id));
incoming.delete(props.id);
const source = computed(() => props.files[0]);
/** A Word file opens ready to write in. Other kinds open in the reader. */
const word = computed(() => /\.docx$/i.test(source.value?.name ?? ''));
const plain = computed(
  () => source.value?.info?.type === 'document' && source.value.info.format === 'txt' && /\.txt$/i.test(source.value.name),
);
const editing = ref(!!sent.value || word.value);
const useSent = ref(!!sent.value);
// A view stays once it was open, so going to the other one keeps the place, the undo steps and unsaved words.
const written = ref(editing.value);
const refusal = ref('');
function write() {
  refusal.value = '';
  written.value = editing.value = true;
}
function begin(template: Template) {
  sent.value = { name: template.name, blocks: template.make() };
  useSent.value = true;
  write();
}
/** Back from writing: to the original pages of a file, or to the list of documents. */
function putAside() {
  editing.value = false;
  if (source.value) {
    if (!result.value) void load();
    return;
  }
  written.value = useSent.value = false;
  void refreshHistory();
  void readShelf();
}
function refuse(reason: string) {
  written.value = false;
  refusal.value = reason;
  putAside();
}
const additions = import.meta.glob<import('vue').Component>('../documents/{organise,export}.vue', {
  import: 'default',
});
const slot = (name: string) => {
  const load = additions['../documents/' + name + '.vue'];
  return load && defineAsyncComponent(load);
};
const Organise = slot('organise'),
  ExportText = slot('export');
const starts: readonly Template[] = [
  { name: 'Blank page', about: 'An empty document', make: () => [{ text: '', locked: false }] },
  ...templates,
];
const own = computed(() => kept.value.filter((k) => k.kind === 'template'));
const removing = ref<Kept>();
async function removeKept() {
  const item = removing.value;
  removing.value = undefined;
  if (item) await forgetKept(item.id).catch(report);
}
const query = ref(''),
  saving = ref(false);
const recent = computed(() =>
  history.value.filter((h) => h.file && isDocument(h.name) && h.name.toLowerCase().includes(query.value.toLowerCase().trim())),
);
const result = shallowRef<OfficePreview | null>(null);
const reader = computed<Extract<Tab, { kind: 'document' }> | null>(() =>
  result.value && source.value
    ? {
        id: props.id,
        kind: 'document',
        mode: 'view',
        session: result.value.session,
        title: source.value.name,
        file: source.value,
      }
    : null,
);
const problem = ref<{ title: string; next: string } | null>(null),
  loading = ref(false);
let alive = true,
  stopped = false;
function release(session: string) {
  forget(session);
  void call('close', { session }).catch(report);
}
async function load() {
  const file = source.value;
  if (!file || loading.value) return;
  stopped = false;
  problem.value = null;
  loading.value = true;
  try {
    const p = (await call('officePreview', { ask: { act: 'open', handle: file.handle } })) as OfficePreview;
    if (!alive || stopped) {
      release(p.session.session);
      return;
    }
    result.value = p;
    void rememberCover(file, p.session, () => alive).catch(() => {});
    void refreshHistory();
  } catch (e) {
    if (alive && !stopped) problem.value = explain(asError(e));
  } finally {
    loading.value = false;
  }
}
function stop() {
  if (!loading.value || stopped || !source.value) return;
  stopped = true;
  problem.value = { title: 'Preview cancelled', next: 'Your file is unchanged. Open the preview again when you’re ready.' };
  void call('officePreview', { ask: { act: 'cancel', handle: source.value.handle } }).catch(report);
}
onMounted(() => {
  if (source.value) return editing.value ? undefined : load();
  if (!editing.value) void readShelf();
  return refreshHistory();
});
// A link from a note names a page, and only the reader has pages.
usePlace(
  () => source.value?.handle,
  () => editing.value && putAside(),
);
onBeforeUnmount(() => {
  alive = false;
  stop();
  if (result.value) release(result.value.session.session);
});
const shelf = ref<HTMLElement>();
function finishOpen() {
  const opened = active.value;
  if (
    activeId.value !== props.id &&
    (opened.kind === 'document' || (opened.kind === 'tool' && opened.tool === 'document-studio' && opened.files.length > 0)) &&
    !source.value &&
    !editing.value
  )
    closeTab(props.id);
}
async function choose() {
  try {
    await openFiles(await call('pickFiles', { many: true, kinds: ['document'], only: documents }));
    finishOpen();
  } catch (e) {
    report(e);
  }
}
async function remove(h: HistoryItem) {
  if (h.file) covers.delete(h.file.revision);
  await call('forgetHistory', { id: h.id }).catch(report);
  await refreshHistory();
}
async function save(edit = false) {
  const r = reader.value;
  if (!r || saving.value) return;
  saving.value = true;
  try {
    const choice = await call('pickSave', { name: r.title.replace(/\.[^.]+$/, '') + '.pdf' });
    if (!choice || !alive) return;
    const file = (await call('officePreview', {
      ask: { act: 'copy', grant: choice.grant, session: r.session.session },
    })) as OpenedFile;
    await refreshHistory();
    if (edit && alive) await openFiles([file], 'edit');
    else notify('Saved ' + file.name, 'The original is unchanged.');
  } catch (e) {
    report(e);
  } finally {
    saving.value = false;
  }
}
const warnings = computed(() => result.value?.warnings ?? []);
const similar = computed(() => warnings.value.some((w) => w.code === 'fonts-missing'));
</script>
<template>
  <Shown v-if="written" :on="editing">
    <WordReview :id="id" :file="source" :input="useSent ? sent : undefined" @close="putAside" @refuse="refuse" />
  </Shown>
  <section v-if="!source && !editing" class="library scroll" data-studio="document">
    <StudioScene
      kind="document"
      :style="{ height: 'max(330px, 56%)' }"
      :actions="[
        { label: 'Open document', run: choose },
        { label: 'New document', run: write },
        {
          label: 'Recent documents',
          run: () => {
            shelf?.scrollIntoView();
            shelf?.focus();
          },
        },
      ]"
    />
    <div class="shelf starts">
      <h2>Start with</h2>
      <div class="cards">
        <button v-for="t of starts" :key="t.name" type="button" class="start" @click="begin(t)">
          <strong>{{ t.name }}</strong><small>{{ t.about }}</small>
        </button>
      </div>
      <template v-if="own.length || shelfProblem">
        <h2 class="own">Your templates</h2>
        <p v-if="shelfProblem" role="alert">{{ shelfProblem }}</p>
        <div class="cards">
          <div v-for="k of own" :key="k.id" class="mine">
            <button type="button" class="start" @click="begin({ name: k.name, about: '', make: () => fresh(k) })">
              <strong class="clip" dir="auto">{{ k.name }}</strong><small>Your template</small>
            </button>
            <button type="button" class="icon-btn" :aria-label="'Remove template ' + k.name" title="Remove" @click="removing = k">
              <AppIcon name="close" :size="16" />
            </button>
          </div>
        </div>
      </template>
    </div>
    <div class="shelf" ref="shelf" tabindex="-1">
      <div class="row">
        <h2 class="grow">Recent documents</h2>
        <input
          v-if="settings.keepRecents"
          v-model="query"
          type="search"
          class="input"
          aria-label="Search recent documents"
          placeholder="Search by name"
        />
      </div>
      <ul v-if="recent.length">
        <li v-for="h of recent" :key="h.id" class="row">
          <button type="button" class="entry grow" @click="reopen(h).then(finishOpen)">
            <img v-if="covers.has(h.file!.revision)" :src="covers.get(h.file!.revision)" alt="" /><FileThumb
              v-else
              :handle="h.file!.handle"
              :name="h.name"
              :size="48"
            />
            <span class="clip">{{ h.name }}</span><span class="muted">{{ h.name.split('.').pop()?.toUpperCase() }}</span
            ><span class="muted">{{ new Date(h.at * 1000).toLocaleDateString() }}</span>
          </button>
          <component :is="Organise" v-if="Organise" :item="h" />
          <button
            type="button"
            class="icon-btn"
            title="Remove from list"
            :aria-label="'Remove ' + h.name + ' from list'"
            @click="remove(h)"
          >
            <AppIcon name="close" />
          </button>
        </li>
      </ul>
      <div v-else class="blank">
        <AppIcon name="doc" :size="36" />
        <h2>{{ query ? 'No matching documents' : 'Read a document or presentation' }}</h2>
        <p>
          {{ query ? 'Try another part of the name.' : 'Open a file to read, search or print it. Save a PDF copy at any time.' }}
        </p>
        <p v-if="!settings.keepRecents">Recent files are turned off in Settings.</p>
      </div>
    </div>
    <ModalDialog v-if="removing" title="Remove this template?" @close="removing = undefined">
      <p>
        <strong>{{ removing.name }}</strong>
      </p>
      <p>Documents that were made from it stay as they are.</p>
      <div class="row">
        <button type="button" class="btn" @click="removing = undefined">Keep it</button>
        <button type="button" class="btn danger" @click="removeKept">Remove</button>
      </div>
    </ModalDialog>
  </section>
  <div v-else-if="source && !reader" v-show="!editing" class="blank" role="status">
    <h1>{{ source.name }}</h1>
    <template v-if="problem"
      ><h2>{{ problem.title }}</h2>
      <p>{{ problem.next }}</p>
      <ImportText v-if="plain" :file="source" :disabled="loading" />
      <button class="btn primary" type="button" :disabled="loading" @click="load">Try again</button></template
    >
    <template v-else
      ><p>Preparing the preview…</p>
      <button class="btn" type="button" @click="stop">Cancel</button></template
    >
  </div>
  <Shown v-else-if="reader && source" :on="!editing">
    <div class="reading">
      <div v-if="refusal" class="notice" role="status">{{ refusal }}</div>
      <div v-if="warnings.length" class="notice">
        <details>
          <summary>
            {{
              similar
                ? 'This preview uses similar fonts. Lines may break in other places.'
                : 'Some parts may look different in this preview.'
            }}
            <span>Details</span>
          </summary>
          <ul>
            <li v-for="(w, i) in warnings" :key="i">{{ note(w) }}</li>
          </ul>
        </details>
      </div>
      <div class="paper">
        <PdfEditor :tab="reader" preview @save-preview="save()">
          <template #previewActions>
            <component :is="ExportText" v-if="ExportText" :tab="reader" />
            <ImportText v-if="plain" :file="source" :disabled="saving" />
            <button v-if="word && !refusal" type="button" class="btn write" :disabled="saving" @click="write">Edit a copy</button>
            <button type="button" class="btn" :disabled="saving" @click="save(true)">Edit as PDF</button>
            <button type="button" class="btn primary" :disabled="saving" @click="save()">Save as PDF</button>
          </template>
        </PdfEditor>
      </div>
    </div>
  </Shown>
</template>
<style scoped>
.shelf input {
  width: min(270px, 42%);
}
.entry img {
  box-shadow: 0 0 0 1px var(--line);
  border-radius: 4px;
}
.library,
.reading {
  height: 100%;
  min-width: 0;
}
.reading {
  display: flex;
  flex-direction: column;
}
.paper {
  min-height: 0;
  flex: 1;
}
.shelf {
  max-width: 980px;
  margin: auto;
  padding: 24px;
}
.starts {
  padding-bottom: 0;
}
.cards {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(144px, 1fr));
  gap: 12px;
  margin-top: 12px;
}
.start {
  display: grid;
  gap: 4px;
  align-content: start;
  min-height: 96px;
  padding: 12px;
  text-align: left;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 12px;
}
.own {
  margin-top: 16px;
}
.mine {
  position: relative;
  min-width: 0;
}
.mine .start {
  width: 100%;
  height: 100%;
  padding-right: 40px;
}
.mine .icon-btn {
  position: absolute;
  top: 4px;
  right: 4px;
}
.start:hover {
  border-color: var(--accent);
}
.start small {
  color: var(--muted);
  font-size: 12px;
}
.shelf ul {
  list-style: none;
  padding: 0;
}
.shelf li {
  border-bottom: 1px solid var(--line);
  padding: 8px 0;
}
.entry {
  display: grid;
  grid-template-columns: 48px minmax(0, 1fr) 64px 108px;
  align-items: center;
  text-align: left;
  gap: 12px;
  padding: 8px;
  border-radius: 9px;
  min-width: 0;
}
.entry:hover,
.blank {
  background: var(--sunken);
}
.entry img {
  width: 48px;
  max-height: 60px;
  object-fit: contain;
}
.blank {
  display: flex;
  align-items: center;
  justify-content: center;
  text-align: center;
  flex-direction: column;
  gap: 12px;
  min-height: 280px;
  padding: 24px;
  overflow-wrap: anywhere;
  border-radius: 14px;
  margin: 16px;
}
.blank p {
  color: var(--muted);
  max-width: 420px;
  line-height: 1.55;
}
.notice {
  padding: 8px 16px;
  font-size: 13px;
  background: var(--tint);
  max-height: 30%;
  overflow: auto;
}
summary {
  cursor: pointer;
}
summary span {
  text-decoration: underline;
  margin-left: 8px;
}
@media (max-width: 980px) {
  .entry {
    grid-template-columns: 48px minmax(0, 1fr) 48px 88px;
  }
  .shelf {
    padding: 16px;
  }
  .page-head {
    padding: 24px 16px 12px;
    flex-wrap: wrap;
  }
}
</style>
