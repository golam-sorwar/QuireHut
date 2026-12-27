<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Warning } from '@/bindings/Warning';
import { call, asError } from '@/lib/bridge';
import { explain, note } from '@/lib/format';
import { useShortcuts } from '@/lib/shortcuts';
import { savers, unsaved, settings } from '@/lib/store';
import StudioHeader from '@/components/work/StudioHeader.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import AppIcon from '@/components/AppIcon.vue';
import Letters from './Letters.vue';
import type { WordInput } from './inbox';
import { display, fromInput, paragraph, tableBlock, type Appearance, type Picture } from './layout';
import WordTable from './WordTable.vue';
import WordPicture from './WordPicture.vue';
import WordFormat from './WordFormat.vue';
import WordPages from './WordPages.vue';
import WordPaper from './WordPaper.vue';
import { compare, edit, resolve, type Block, type Review } from './review';

const props = defineProps<{ id: string; file?: OpenedFile; input?: WordInput }>();
const emit = defineEmits<{ close: [] }>();
const letters = ref(false),
  settingPaper = ref(false);
function initials(name?: string) {
  return (name?.trim() || 'Reviewer')
    .split(/\s+/u)
    .slice(0, 2)
    .map((part) => Array.from(part)[0])
    .join('')
    .toLocaleUpperCase();
}
function moment(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.valueOf()) ? '' : date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
}
const title = computed(
  () => props.file?.name ?? (props.input?.name ? props.input.name.replace(/\.docx$/i, '') + '.docx' : 'Untitled.docx'),
);
const pages = ref(false),
  replacement = ref(''),
  confirmation = ref(false);
const formatter = ref<InstanceType<typeof WordFormat>>();
const copied = shallowRef<Appearance>();
const mode = ref('edit'),
  index = ref(0),
  rail = ref(true),
  panel = ref(true),
  message = ref(''),
  busy = ref(false),
  leave = ref(false);
const draft = ref(''),
  query = ref(''),
  page = ref<HTMLElement>(),
  shell = ref<HTMLElement>();
const loaded = shallowRef<Review>(),
  blocks = shallowRef<Block[]>([]),
  saved = shallowRef<Block[]>([]);
const back = shallowRef<Block[][]>([]),
  forward = shallowRef<Block[][]>([]);
const selected = computed(() => blocks.value[index.value]);
const changes = computed(() =>
  blocks.value.map((block, i) => ({ block, i })).filter(({ block }) => block.before !== undefined || block.comment),
);
const pending = computed(() => changes.value.filter(({ block }) => block.before !== undefined).length);
const words = computed(() => blocks.value.reduce((sum, b) => sum + (b.text.match(/\S+/gu)?.length ?? 0), 0));
const list = computed(() =>
  blocks.value
    .map((block, i) => ({ block, i }))
    .filter(({ block, i }) => (query.value ? block.text.toLowerCase().includes(query.value.toLowerCase()) : block.heading || !i)),
);
const dirty = computed(() => blocks.value !== saved.value || !!draft.value.trim());
const ready = computed(() => !!loaded.value && !busy.value);
const status = computed(() =>
  busy.value
    ? 'Working…'
    : dirty.value
      ? 'Unsaved copy'
      : savedOnce.value
        ? 'Copy saved'
        : props.file
          ? 'Original unchanged'
          : 'New document',
);
const savedOnce = ref(false);
let alive = true;
const read = async (file?: OpenedFile) =>
  (await call('runTool', { kind: 'words.read', handles: file ? [file.handle] : [], params: {} })) as Review;
function error(e: unknown) {
  const problem = explain(asError(e));
  message.value = problem.title + ' ' + problem.next;
}
onMounted(async () => {
  busy.value = true;
  try {
    const doc = await read(props.file);
    if (!alive) return;
    loaded.value = doc;
    saved.value = doc.blocks;
    blocks.value = props.input ? fromInput(props.input) : doc.blocks;
    if (props.input?.lettersFrom) letters.value = true;
    index.value = Math.max(0, blocks.value.findIndex(paragraph));
    busy.value = false;
    if (!blocks.value.length) append();
    if (!props.file) focus(index.value);
  } catch (e) {
    error(e);
  } finally {
    busy.value = false;
  }
});
function change(next: Block[]) {
  if (busy.value) return;
  back.value = [...back.value.slice(-99), blocks.value];
  forward.value = [];
  blocks.value = next;
  message.value = '';
}
function replace(i: number, b: Block) {
  const next = blocks.value.slice();
  next[i] = b;
  change(next);
}
function input(event: Event) {
  const block = selected.value;
  if (!block || busy.value) return;
  const next = edit(block, (event.target as HTMLTextAreaElement).value, mode.value === 'suggest', settings.author);
  if (next !== block) replace(index.value, next);
  if (next.before !== undefined && !pages.value) panel.value = true;
}
function undo(redo = false) {
  const from = redo ? forward : back,
    to = redo ? back : forward;
  if (busy.value || !from.value.length) return;
  if (draft.value.trim() && (from.value.at(-1)?.length ?? 0) <= index.value) {
    message.value = 'Add or clear the comment before removing its paragraph.';
    panel.value = true;
    return;
  }
  to.value = [...to.value, blocks.value];
  blocks.value = from.value.at(-1)!;
  from.value = from.value.slice(0, -1);
  index.value = Math.min(index.value, blocks.value.length - 1);
}
function focus(i: number) {
  if (i !== index.value && draft.value.trim()) {
    message.value = 'Add or clear the comment before switching paragraphs.';
    return;
  }
  index.value = i;
  void nextTick(() => {
    const target = page.value?.querySelector<HTMLElement>('[data-at="' + i + '"]');
    target?.focus();
    target?.scrollIntoView?.({ block: 'nearest' });
  });
}
function append() {
  if (draft.value.trim()) {
    message.value = 'Finish your comment first.';
    return;
  }
  change([...blocks.value, { text: '', locked: false }]);
  focus(blocks.value.length - 1);
}
const canFormat = computed(() => ready.value && paragraph(selected.value));
function object(block: Block) {
  if (!ready.value || draft.value.trim()) return;
  change([...blocks.value, block]);
  focus(blocks.value.length - 1);
}
function insertTable() {
  object(tableBlock({ header: true, rows: Array.from({ length: 3 }, () => ['', '', '']) }));
}
async function insertPicture() {
  if (!ready.value || draft.value.trim()) return;
  busy.value = true;
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['file'], any: true });
    if (!file || !alive) return;
    const picture = (await call('runTool', { kind: 'words.picture', handles: [file.handle], params: {} })) as Picture;
    if (!alive) return;
    busy.value = false;
    object({ text: '', locked: false, picture });
    message.value = 'Added a reduced PNG without camera metadata. The original picture is unchanged.';
  } catch (e) {
    error(e);
  } finally {
    busy.value = false;
  }
}
function toggle(key: 'bold' | 'italic' | 'underline') {
  const b = selected.value;
  if (!paragraph(b)) return;
  replace(index.value, { ...b, format: { ...b.format, [key]: !b.format?.[key] } });
}
function showPages(on: boolean) {
  pages.value = on;
  if (on) panel.value = false;
}
function find() {
  rail.value = true;
  void nextTick(() => shell.value?.querySelector<HTMLInputElement>('input[type=search]')?.focus());
}
const replaceCount = computed(() =>
  query.value ? blocks.value.reduce((sum, b) => sum + (paragraph(b) ? b.text.split(query.value).length - 1 : 0), 0) : 0,
);
function replaceAll() {
  if (!query.value || !replaceCount.value) return;
  const q = query.value;
  change(
    blocks.value.map((b) =>
      paragraph(b) ? edit(b, b.text.split(q).join(replacement.value), mode.value === 'suggest', settings.author) : b,
    ),
  );
  confirmation.value = false;
}
function tableFocus(i: number) {
  if (!draft.value.trim()) index.value = i;
}
function resolveSome(accept: boolean, i?: number) {
  change(blocks.value.map((b, n) => (b.before !== undefined && (i === undefined || i === n) ? resolve(b, accept) : b)));
}
function addComment() {
  const b = selected.value;
  if (!b || b.locked || !draft.value.trim()) return;
  replace(index.value, {
    ...b,
    author: b.author ?? settings.author,
    date: b.date ?? new Date().toISOString(),
    comment: (b.comment ? b.comment + '\nReply — ' : '') + draft.value.trim(),
  });
  draft.value = '';
}
function done(i: number) {
  const b = { ...blocks.value[i]! };
  delete b.comment;
  if (b.before === undefined) {
    delete b.date;
    delete b.author;
  }
  replace(i, b);
}
async function older() {
  if (!ready.value) return;
  busy.value = true;
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['document'] });
    if (!file || !alive) return;
    if (!/\.docx$/i.test(file.name)) {
      message.value = 'Choose an earlier DOCX file.';
      return;
    }
    const doc = await read(file);
    if (!alive) return;
    const next = compare(blocks.value, doc.blocks, settings.author);
    if (!next) {
      message.value =
        'Compare needs matching paragraphs. Existing suggestions and protected content must match the earlier version.';
      return;
    }
    if (!next.some((b, i) => b !== blocks.value[i])) {
      message.value = 'No new differences in matching paragraphs. Existing suggestions are unchanged.';
      return;
    }
    busy.value = false;
    change(next);
    panel.value = true;
    message.value =
      'Compared paragraph text with ' +
      file.name +
      '. Refuse a new suggestion to restore its earlier wording. Formatting and objects were not compared.';
  } catch (e) {
    error(e);
  } finally {
    busy.value = false;
  }
}
async function save(format = 'docx'): Promise<boolean> {
  if (!ready.value) return false;
  if (draft.value.trim()) {
    panel.value = true;
    message.value = 'Add or clear the comment before saving.';
    return false;
  }
  busy.value = true;
  message.value = '';
  try {
    const choice = await call('pickSave', {
      name: title.value.replace(/\.docx$/i, '') + (props.file ? ' (edited)' : '') + '.' + format,
    });
    if (!choice || !alive) return false;
    const snapshot = blocks.value;
    const result = (await call('runTool', {
      kind: 'words.save',
      saveGrant: choice.grant,
      handles: props.file ? [props.file.handle] : [],
      params: { revision: loaded.value!.revision, comments: loaded.value!.comments, blocks: snapshot, format },
    })) as { warnings: Warning[] };
    if (format === 'docx') {
      saved.value = snapshot;
      savedOnce.value = true;
    }
    message.value =
      (format === 'docx'
        ? 'Word copy saved.'
        : 'Exported ' + format.toUpperCase() + ' with proposed wording. Save a Word copy to keep review marks.') +
      ' ' +
      (result.warnings ?? []).map((w) => note(w)).join(' ');
    return format === 'docx' && !dirty.value;
  } catch (e) {
    error(e);
    return false;
  } finally {
    busy.value = false;
  }
}
const oldGuard = unsaved.get(props.id),
  oldSaver = savers.get(props.id);
const guard = () => dirty.value,
  saveCopy = () => save();
unsaved.set(props.id, guard);
savers.set(props.id, saveCopy);
onBeforeUnmount(() => {
  alive = false;
  if (unsaved.get(props.id) === guard) {
    if (oldGuard) unsaved.set(props.id, oldGuard);
    else unsaved.delete(props.id);
  }
  if (savers.get(props.id) === saveCopy) {
    if (oldSaver) savers.set(props.id, oldSaver);
    else savers.delete(props.id);
  }
});
function close() {
  if (!busy.value) {
    if (dirty.value) leave.value = true;
    else emit('close');
  }
}
async function saveAndExit() {
  if (await save()) emit('close');
  else leave.value = false;
}
useShortcuts({
  save: saveCopy,
  'save-as': saveCopy,
  undo: () => undo(),
  redo: () => undo(true),
  find,
  print: () => {
    message.value = 'Save as PDF to check the print layout before printing.';
  },
});
function keys(e: KeyboardEvent) {
  if (!(e.ctrlKey || e.metaKey) || e.isComposing) return;
  const key = e.key.toLowerCase();
  if (e.target instanceof HTMLTextAreaElement && e.target.hasAttribute('data-at') && ['b', 'i', 'u'].includes(key)) {
    e.preventDefault();
    e.stopPropagation();
    toggle(key === 'b' ? 'bold' : key === 'i' ? 'italic' : 'underline');
    return;
  }
  if ((key === 'z' || key === 'y') && e.target instanceof HTMLElement && e.target.hasAttribute('data-at')) {
    e.preventDefault();
    e.stopPropagation();
    undo(e.shiftKey || key === 'y');
  }
}
const menus = computed(() => ({
  File: [
    ...(!props.file
      ? [
          {
            label: 'Page setup',
            run: () => {
              settingPaper.value = true;
            },
            disabled: !ready.value,
          },
        ]
      : []),
    { label: 'Save a Word copy', run: saveCopy, disabled: !ready.value },
    ...['pdf', 'html', 'md', 'txt'].map((f) => ({
      label: 'Export ' + (f === 'md' ? 'Markdown' : f.toUpperCase()),
      run: () => save(f),
      disabled: !ready.value,
    })),
    { label: 'Return to ' + (props.file ? 'preview' : 'documents'), run: close, disabled: busy.value },
  ],
  Edit: [
    { label: 'Undo', run: () => undo(), disabled: !back.value.length },
    { label: 'Redo', run: () => undo(true), disabled: !forward.value.length },
    { label: 'Add paragraph', run: append, disabled: !ready.value },
  ],
  View: [
    { label: 'Find and replace', run: find },
    { label: pages.value ? 'Hide pages' : 'Show pages', run: () => showPages(!pages.value), disabled: !ready.value },
    { label: rail.value ? 'Hide outline' : 'Show outline', run: () => (rail.value = !rail.value) },
  ],
  Insert: [
    { label: 'Append table', run: insertTable, disabled: !ready.value || !!draft.value.trim() },
    { label: 'Append picture', run: insertPicture, disabled: !ready.value || !!draft.value.trim() },
    { label: 'Add paragraph', run: append, disabled: !ready.value },
  ],
  Format: [
    { label: 'Colour, alignment and line spacing', run: () => formatter.value?.open(), disabled: !canFormat.value },
    { label: 'Copy formatting', run: () => (copied.value = { ...selected.value?.format }), disabled: !canFormat.value },
    {
      label: 'Apply copied formatting',
      run: () => replace(index.value, { ...selected.value!, format: { ...copied.value } }),
      disabled: !copied.value || !canFormat.value,
    },
  ],
  Letters: [
    {
      label: 'Letters from a list',
      run: () => (letters.value = true),
      disabled: !ready.value || !blocks.value.some(paragraph) || !!draft.value.trim(),
    },
  ],
  Review: [
    { label: 'Compare with earlier DOCX', run: older, disabled: !ready.value },
    { label: 'Accept all', run: () => resolveSome(true), disabled: !pending.value || busy.value },
    { label: 'Refuse all', run: () => resolveSome(false), disabled: !pending.value || busy.value },
  ],
}));
</script>
<template>
  <section ref="shell" class="writer" aria-label="Word copy" @keydown="keys">
    <StudioHeader kind="document" :name="title" :state="status" :menus="menus">
      <template #actions>
        <button class="btn" :disabled="!ready" @click="save('pdf')"><AppIcon name="doc" :size="17" />Save as PDF</button>
        <button class="btn primary" :disabled="!ready" @click="save()"><AppIcon name="save" :size="17" />Save copy</button>
      </template>
      <template #toolbar>
        <button class="btn quiet" :disabled="busy" @click="close" :title="file ? 'Preview' : 'Documents'">
          <AppIcon name="book" :size="18" /><span class="sr">{{ file ? 'Preview' : 'Documents' }}</span>
        </button>
        <button class="btn quiet" :aria-pressed="rail" @click="rail = !rail" title="Outline">
          <AppIcon name="sidebar" :size="18" /><span class="sr">Outline</span>
        </button>
        <button class="btn quiet" :disabled="busy || !back.length" @click="undo()" title="Undo">
          <AppIcon name="undo" :size="18" /><span class="sr">Undo</span>
        </button>
        <button class="btn quiet" :disabled="busy || !forward.length" @click="undo(true)" title="Redo">
          <AppIcon name="redo" :size="18" /><span class="sr">Redo</span>
        </button>
        <span class="separator" />
        <WordFormat ref="formatter" v-if="selected" :block="selected" :disabled="!canFormat" @change="(b) => replace(index, b)" />
        <span class="separator" />
        <button
          v-if="!file"
          class="btn quiet"
          aria-label="Page setup"
          title="Paper, margins, header and footer"
          :disabled="!ready"
          @click="settingPaper = true"
        >
          <AppIcon name="settings" :size="18" />
        </button>
        <button
          class="btn quiet"
          title="Append table"
          aria-label="Insert table"
          :disabled="!ready || !!draft.trim()"
          @click="insertTable"
        >
          <AppIcon name="table" :size="18" />
        </button>
        <button
          class="btn quiet"
          title="Append a reduced PNG or JPEG copy without camera metadata"
          aria-label="Insert picture"
          :disabled="!ready || !!draft.trim()"
          @click="insertPicture"
        >
          <AppIcon name="image" :size="18" />
        </button>
        <select v-model="mode" class="input" aria-label="Writing mode">
          <option value="edit">Editing</option>
          <option value="suggest">Suggesting</option>
        </select>
        <button class="btn quiet" title="Add paragraph" :disabled="!ready" @click="append">
          <AppIcon name="plus" :size="16" /><span class="sr">Add paragraph</span>
        </button>
        <button class="btn quiet" title="Compare" :disabled="!ready" @click="older">
          <AppIcon name="compare" :size="17" /><span class="sr">Compare</span>
        </button>
        <button
          class="btn quiet"
          title="Letters from a list"
          :disabled="!ready || !blocks.some(paragraph) || !!draft.trim()"
          @click="letters = true"
        >
          <AppIcon name="table" :size="17" /><span class="sr">Letters from a list</span>
        </button>
        <button
          class="btn quiet"
          aria-label="Show pages"
          title="Preview the current PDF layout"
          :aria-pressed="pages"
          :disabled="!ready"
          @click="showPages(!pages)"
        >
          <AppIcon name="book" :size="18" /><span class="wide-name">Show pages</span>
        </button>
        <button class="btn quiet" aria-label="Find and replace" title="Find and replace" @click="find">
          <AppIcon name="search" :size="18" />
        </button>
        <button
          class="btn quiet review-toggle"
          :aria-pressed="panel"
          @click="
            pages = false;
            panel = !panel;
          "
        >
          <AppIcon name="note" :size="17" />Review ({{ changes.length + (loaded?.notes?.length ?? 0) }})
        </button>
      </template>
    </StudioHeader>
    <div v-if="message" class="status" role="status">{{ message }}</div>
    <div v-if="loaded?.blocks.some((b) => b.hidden)" class="status">
      Hidden text stays in the Word copy. Letters omit paragraphs with hidden text.
    </div>
    <div class="desk">
      <aside v-if="rail" class="outline scroll">
        <h2>Outline</h2>
        <input v-model.trim="query" type="search" class="input" placeholder="Find text" aria-label="Find text" />
        <template v-if="query"
          ><input v-model="replacement" type="text" aria-label="Replace with" class="input" placeholder="Replace with" /><button
            class="btn"
            :disabled="!replaceCount || !ready"
            @click="confirmation = true"
          >
            Replace all ({{ replaceCount }})</button
          ><small>Exact case · Editable text</small></template
        >
        <button v-for="{ block, i } of list" :key="i" class="entry clip" :aria-current="index === i" @click="focus(i)">
          {{ block.text.slice(0, 80) || 'Paragraph ' + (i + 1) }}
        </button>
        <span v-if="!list.length && query" class="muted">No matches.</span>
      </aside>
      <div class="canvas scroll">
        <article ref="page">
          <p v-if="!loaded" class="muted">{{ busy ? 'Opening the copy…' : 'Return to the preview to read this document.' }}</p>
          <div v-for="(b, i) of blocks" :key="i" class="block" :class="{ heading: b.heading, proposed: b.before !== undefined }">
            <div v-if="b.format?.pageBreak" class="break"><span>Page break</span></div>
            <WordTable
              v-if="b.table"
              :name="'Table ' + (i + 1)"
              :grid="b.table"
              :locked="b.locked"
              :data-at="i"
              :disabled="busy || !!draft.trim()"
              @select="tableFocus(i)"
              @change="(next) => replace(i, next)"
            />
            <WordPicture
              v-else-if="b.picture"
              :picture="b.picture"
              :data-at="i"
              :disabled="busy"
              @change="(picture) => replace(i, { ...b, picture })"
            />
            <div v-else-if="b.locked" tabindex="0" :data-at="i" class="locked">
              <small>{{
                b.before !== undefined
                  ? 'Tracked paragraph · Accept or refuse in Review'
                  : loaded?.blocks[i]?.before !== undefined
                    ? 'Resolved · Read only'
                    : 'Kept as it is'
              }}</small>
              <div>{{ b.text }}</div>
            </div>
            <textarea
              v-else-if="index === i"
              :data-at="i"
              :disabled="busy"
              :value="b.text"
              :style="display(b)"
              dir="auto"
              spellcheck="true"
              :rows="
                Math.min(
                  22,
                  b.text.split('\n').reduce((n, s) => n + Math.max(1, Math.ceil(s.length / 62)), 0),
                )
              "
              :aria-label="'Paragraph ' + (i + 1)"
              placeholder="Write here…"
              @input="input"
            />
            <button
              v-else
              class="para"
              dir="auto"
              :style="display(b)"
              :data-at="i"
              :aria-label="'Edit paragraph ' + (i + 1)"
              :disabled="busy"
              @click="focus(i)"
            >
              {{ b.text || ' ' }}
            </button>
          </div>
        </article>
      </div>
      <WordPages
        v-if="pages && loaded"
        :blocks="blocks"
        :file="file"
        :comments="loaded.comments"
        :revision="loaded.revision"
        @close="showPages(false)"
      />
      <aside v-if="panel && !pages" class="review scroll">
        <h2>
          Review <small>{{ pending }} pending</small>
        </h2>
        <p class="muted">
          Review one paragraph at a time. Word keeps suggestions and comments. PDF and text use proposed wording.
        </p>
        <p v-if="loaded?.blocks.some((b) => b.before !== undefined)" class="muted">
          Accept or refuse imported text changes by paragraph. More complex changes stay in the original parts.
        </p>
        <template v-if="loaded?.comments && paragraph(selected)">
          <label class="sr" for="word-comment">Paragraph {{ index + 1 }}</label>
          <textarea
            id="word-comment"
            v-model="draft"
            class="input"
            rows="2"
            maxlength="4000"
            aria-label="Comment"
            :disabled="busy"
            :placeholder="'Comment on paragraph ' + (index + 1) + '…'"
          />
          <button class="btn" :disabled="busy || !draft.trim()" @click="addComment">
            {{ selected.comment ? 'Reply' : 'Add comment' }}
          </button>
        </template>
        <p v-else-if="loaded && !loaded.comments" class="muted">Imported comments are read-only. Add new comments in Word.</p>
        <div v-if="pending > 1" class="row">
          <button class="btn" :disabled="busy" @click="resolveSome(true)">Accept all</button
          ><button class="btn" :disabled="busy" @click="resolveSome(false)">Refuse all</button>
        </div>
        <section
          v-for="{ block: b, i } of changes"
          :key="i"
          class="card"
          :class="{ suggestion: b.before !== undefined && !b.comment, active: i === index }"
        >
          <button class="card-title" @click="focus(i)" :title="'Go to paragraph ' + (i + 1)">
            <span class="badge" aria-hidden="true">{{ initials(b.author) }}</span><span class="clip">{{
              b.author || 'Reviewer'
            }}</span>
            <span class="sr"> · Paragraph {{ i + 1 }}</span>
            <small v-if="b.date" :title="new Date(b.date).toLocaleString()">{{ moment(b.date) }}</small>
          </button>
          <template v-if="b.before !== undefined"
            ><del>{{ b.before }}</del
            ><ins>{{ b.text }}</ins>
            <div class="row">
              <button class="decision yes" :disabled="busy" @click="resolveSome(true, i)">Accept</button
              ><button class="decision no" :disabled="busy" @click="resolveSome(false, i)">Refuse</button>
            </div></template
          >
          <template v-if="b.comment"
            ><p>{{ b.comment }}</p>
            <button class="decision" :disabled="busy" @click="done(i)">Remove comment</button></template
          >
        </section>
        <section v-for="(note, n) of loaded?.notes" :key="'note' + n" class="card">
          <button v-if="note.index !== null" class="card-title" @click="focus(note.index)">
            <span class="badge" aria-hidden="true">{{ initials(note.author) }}</span><span class="clip">{{
              note.author || 'Reviewer'
            }}</span
            ><span class="sr"> · Paragraph {{ note.index + 1 }}</span>
            <small v-if="note.date" :title="new Date(note.date).toLocaleString()">{{ moment(note.date) }}</small>
          </button>
          <strong v-else>{{ note.author || 'Reviewer' }}</strong>

          <p>{{ note.text }}</p>
        </section>
      </aside>
    </div>
    <footer>
      {{ words.toLocaleString() }} words · {{ blocks.length }} paragraphs and objects · Paragraph formatting · Show pages for PDF
      layout
    </footer>
    <ModalDialog v-if="confirmation" title="Replace matching text?" @close="confirmation = false"
      ><p>
        Change {{ replaceCount }} occurrences of “{{ query }}” in editable paragraphs.
        {{ replacement ? 'Use “' + replacement + '” instead.' : 'Remove the matching text.' }}
      </p>
      <div class="row">
        <button class="btn" @click="confirmation = false">Cancel</button
        ><button class="btn primary" @click="replaceAll">Replace</button>
      </div></ModalDialog
    >
    <WordPaper
      v-if="settingPaper && !file && blocks[0]"
      :paper="blocks[0].paper"
      @close="settingPaper = false"
      @apply="
        (paper) => {
          replace(0, { ...blocks[0]!, paper });
          settingPaper = false;
          message = 'Page setup applied. Check the layout with Show pages.';
        }
      "
    />
    <Letters
      :initial="props.input?.lettersFrom"
      v-if="letters && loaded"
      :blocks="blocks"
      :index="index"
      :revision="loaded.revision"
      :file="file"
      @change="(i, text) => replace(i, edit(blocks[i]!, text, false))"
      @close="letters = false"
    />
    <ModalDialog v-if="leave" title="Save your Word copy?" @close="leave = false"
      ><p>Leaving discards unsaved changes. Your original stays unchanged.</p>
      <div class="row">
        <button class="btn" :disabled="busy" @click="leave = false">Keep editing</button
        ><button class="btn" :disabled="busy" @click="emit('close')">Discard</button
        ><button class="btn primary" :disabled="busy" @click="saveAndExit">Save copy</button>
      </div></ModalDialog
    >
  </section>
</template>
<style scoped>
.writer {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  container-type: inline-size;
  background: var(--panel);
  --blue: #2456b8;
  --green: #116b48;
  --red: #a63843;
}
.writer select[aria-label='Writing mode'] {
  width: auto;
  min-width: 102px;
  color: var(--blue);
  background: var(--panel);
  border-color: transparent;
  box-shadow: var(--shadow-1);
  font-weight: 550;
  flex: none;
}
.writer .studio-head .quiet {
  gap: 5px;
  padding: 5px 8px;
  border-color: transparent;
}
.writer .studio-head .quiet[aria-pressed='true'] {
  color: var(--blue);
  background: var(--panel);
}
.review-toggle {
  margin-left: auto;
}
textarea {
  resize: none;
}
[data-theme='dark'] .writer {
  --blue: #a5c1ff;
  --green: #86dbac;
  --red: #ffacb4;
}
[data-theme='contrast'] .writer {
  --blue: var(--ink);
  --green: var(--ink);
  --red: var(--ink);
}
.desk {
  display: flex;
  min-height: 0;
  flex: 1;
  position: relative;
}
aside {
  padding: 16px;
  flex: none;
  width: 176px;
  overflow: auto;
  background: var(--panel);
}
h2 {
  font-size: 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 6px 9px;
  border-radius: 7px;
  background: var(--sunken);
  margin: 0 0 9px;
}
small {
  font-size: 12px;
  color: var(--muted);
  font-weight: 400;
  display: block;
}
.entry {
  display: block;
  width: 100%;
  border-radius: 7px;
  color: var(--ink);
  text-align: left;
  background: none;
  border: 0;
  padding: 8px 10px;
  max-width: 100%;
  font-weight: 600;
}
.entry[aria-current='true'] {
  color: var(--blue);
  background: color-mix(in srgb, var(--blue) 12%, var(--panel));
}
.review {
  position: relative;
  width: 286px;
  font-size: 13px;
  border-left: 1px solid var(--line);
}
.outline {
  border-right: 1px solid var(--line);
  padding-inline: 10px;
  background: color-mix(in srgb, var(--sunken) 25%, var(--panel));
}
.canvas {
  background: var(--stage);
  flex: 1;
  min-width: 0;
  overflow: auto;
  padding: 24px;
}
article {
  min-height: 100%;
  max-width: 660px;
  margin: auto;
  padding: clamp(22px, 6cqw, 76px);
  background: var(--panel);
  border: 1px solid var(--line);
  box-shadow: 0 5px 20px rgb(21 40 33 / 12%);
  font: 15px/1.65 var(--font);
}
.block {
  margin-bottom: 12px;
}
.heading {
  font: 600 18px/1.35 var(--font);
  margin-top: 24px;
}
.heading:first-child {
  font-size: 24px;
  margin-top: 0;
  letter-spacing: -0.3px;
}
.para,
.block textarea,
.locked {
  font: inherit;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  display: block;
  width: 100%;
  text-align: left;
  background: none;
  color: inherit;
  padding: 5px;
  border: 1px solid transparent;
}
.para:hover,
.block textarea:focus {
  border-color: var(--line);
  border-radius: 4px;
}
.block textarea {
  field-sizing: content;
  min-height: 1lh;
  max-height: 24lh;
  caret-color: var(--blue);
}
.proposed .para,
.proposed textarea,
.proposed .locked div {
  color: var(--green);
  text-decoration: underline;
  text-underline-offset: 0.25em;
}
.block textarea:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 3px;
}

.locked {
  border: 1px dashed var(--line);
  max-height: 230px;
  overflow: auto;
}
.card {
  margin-top: 12px;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-left: 3px solid var(--blue);
  border-radius: 8px;
  overflow-wrap: anywhere;
}
.card.active {
  background: color-mix(in srgb, var(--blue) 5%, var(--panel));
}
.card.suggestion {
  border-left-color: var(--green);
}
.card-title {
  display: flex;
  width: 100%;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  font-weight: 600;
  background: transparent;
  border: none;
  padding: 0;
  text-align: left;
  color: var(--ink);
}
.card-title small {
  margin-left: auto;
}
.badge {
  height: 23px;
  min-width: 23px;
  display: grid;
  place-items: center;
  background: var(--blue);
  color: var(--panel);
  font-weight: 600;
  font-size: 10px;
  border-radius: 50%;
}
.suggestion .badge {
  background: var(--green);
}
.decision {
  color: var(--blue);
  font-weight: 500;
  min-height: 26px;
  border: none;
  padding: 1px 5px;
  background: none;
  border-radius: 5px;
}
.decision:hover {
  background: var(--sunken);
  text-decoration: underline;
}
.decision.yes {
  color: var(--green);
}
.decision.no {
  color: var(--red);
}
.card p,
.card del,
.card ins {
  display: block;
  white-space: pre-wrap;
  margin: 8px 0;
}
.card del {
  color: var(--red);
}
.card ins {
  color: var(--green);
}
.review .input,
.outline .input {
  width: 100%;
  margin: 8px 0;
}
.review .row {
  flex-wrap: wrap;
  margin-top: 8px;
}
.status,
footer {
  padding: 8px 16px;
  font-size: 12px;
  border-top: 1px solid var(--line);
  color: var(--muted);
}
.status {
  color: var(--ink);
  max-height: 100px;
  overflow: auto;
}
@container (max-width:980px) {
  .writer .studio-head .quiet {
    padding-inline: 5px;
    gap: 2px;
  }
  .wide-name {
    display: none;
  }
  article {
    padding: 30px;
  }

  aside {
    width: 150px;
    padding: 12px;
  }
  .review {
    width: 245px;
  }
  .canvas {
    padding: 10px;
  }
}
@container (max-width:740px) {
  .desk {
    flex-wrap: wrap;
  }
  .outline,
  .review {
    width: 100%;
    max-height: 27%;
    padding: 8px;
  }
  .canvas {
    min-height: 40%;
    height: 46%;
  }
  .canvas:first-child,
  .canvas:last-child {
    height: 73%;
  }
  .canvas:only-child {
    height: 100%;
  }
}
.break {
  border-top: 1px dashed var(--line-strong);
  font-size: 12px;
  color: var(--muted);
  margin: 18px 0;
}
.writer .studio-head .quiet {
  padding-inline: 6px;
}
.writer .studio-head :deep(.commands) {
  position: relative;
  gap: 2px;
}
@container (max-width:1140px) {
  .wide-name {
    display: none;
  }
  .writer .studio-head .quiet {
    padding-inline: 4px;
  }
}
</style>
