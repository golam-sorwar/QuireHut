<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { NoteFile } from '@/bindings/NoteFile';
import ModalDialog from '@/components/ModalDialog.vue';
import DrawingDialog from '@/markdown/DrawingDialog.vue';
import { ask, Desk } from '@/lib/markdown/desk';
import { written } from '@/lib/markdown/drawings';
import { typed, put } from '@/lib/markdown/text';
import { unsaved } from '@/lib/store';
import { notebook, type NoteList } from '../notebook';
import { pastedPicture } from '../pictures';
import { today } from '../board/tasks';
import { captureMode, pastedTable, pictureText, screenshot } from './tools';

const props = defineProps<{ id: string; flush: () => Promise<boolean>; loading: boolean; chosen: boolean }>();
const emit = defineEmits<{ close: []; chosen: [list: NoteList]; saved: [note: NoteFile, list: NoteList] }>();
const input = useTemplateRef<HTMLTextAreaElement>('input');
const draft = ref(''),
  busy = ref(false),
  failure = ref(''),
  drawing = ref(false);
const capture = ref<'area' | 'screen' | null>(null);
const desk = shallowRef<Desk>();
const previous = unsaved.get(props.id);
const changed = () => busy.value || !!draft.value.length || !!previous?.();
unsaved.set(props.id, changed);
const focus = () => input.value?.focus();
defineExpose({ focus });
let closed = false;
function sync() {
  const d = desk.value;
  if (!d) return;
  const old = d.lines.all();
  if (old === draft.value) return;
  const edit = typed(old, draft.value, input.value?.selectionStart ?? draft.value.length, d.selection.value.start);
  d.edit(put(edit.start, edit.end, edit.text), 'typed');
}
watch(draft, sync, { flush: 'post' });
onMounted(() => {
  // The text box is usable while the folder and recovery session are opening.
  void captureMode().then((value) => {
    capture.value = value;
  });
  void ask<MarkdownOpened>({ act: 'new', name: 'Note.md', text: '' })
    .then((opened) => {
      const d = new Desk(opened);
      if (closed) return d.close();
      desk.value = d;
      sync();
    })
    .catch(() => {
      failure.value = 'Draft recovery is unavailable. Save this note before leaving.';
    });
});
onBeforeUnmount(() => {
  closed = true;
  const d = desk.value;
  if (d) void d.flush().finally(() => d.close());
  if (unsaved.get(props.id) === changed) {
    if (previous) unsaved.set(props.id, previous);
    else unsaved.delete(props.id);
  }
});

async function folder() {
  const list = await notebook<NoteList | null>({ act: props.chosen ? 'list' : 'choose' });
  if (!list) {
    failure.value = 'Choose a notes folder to keep your draft.';
    return;
  }
  if (!props.chosen) emit('chosen', list);
  return list;
}
async function finish(daily = false) {
  if (busy.value || drawing.value) return;
  if (!draft.value) {
    emit('close');
    return;
  }
  if (props.loading) {
    failure.value = 'The notebook is still opening. Save again in a moment.';
    return;
  }
  busy.value = true;
  failure.value = '';
  try {
    if (!(await props.flush())) {
      failure.value = 'The open note could not be saved. Check the notes folder and try again.';
      return;
    }
    const list = await folder();
    if (!list) return;
    const date = today();
    const existing = daily ? list.notes.find((n) => n.title === date) : undefined;
    const note: NoteFile = existing
      ? await notebook<NoteFile>({ act: 'read', id: existing.id })
      : {
          id: '',
          revision: '',
          modified: 0,
          pinned: false,
          tags: [],
          links: [],
          title: daily ? date : '',
          text: daily ? '## Today\n\n- [ ] \n\n## Notes' : '',
        };
    const text = note.text ? note.text + '\n\n' + draft.value : draft.value;
    await desk.value?.flush();
    const saved = await notebook<NoteFile>({ act: 'save', note: { ...note, text }, session: desk.value?.session });
    emit('saved', saved, list);
  } catch {
    failure.value = 'Couldn’t save your note. Check the folder and try again. Your text is still here.';
  } finally {
    busy.value = false;
    await nextTick();
    focus();
  }
}

function insert(value: string, block = true) {
  const el = input.value;
  if (!el) return;
  const start = el.selectionStart,
    end = el.selectionEnd;
  const before = draft.value.slice(0, start),
    after = draft.value.slice(end);
  const added = (block && before ? '\n\n' : '') + value + (block && after ? '\n\n' : '');
  draft.value = before + added + after;
  void nextTick(() => {
    focus();
    input.value?.setSelectionRange(start + added.length, start + added.length);
  });
}

async function add(kind: 'picture' | 'screenshot' | 'text', file?: File) {
  if (busy.value) return;
  failure.value = '';
  busy.value = true;
  try {
    if (kind !== 'text' && !props.chosen && !(await folder())) return;
    if (file && (file.size > 8 * 1024 * 1024 || !['image/png', 'image/jpeg', 'image/webp'].includes(file.type))) {
      failure.value = 'Paste a PNG, JPEG or WebP picture up to 8 MB.';
      return;
    }
    const value = file
      ? await pastedPicture(file)
      : kind === 'text'
        ? await pictureText()
        : capture.value
          ? await screenshot(capture.value)
          : undefined;
    if (value) insert(value);
    else if (value === '')
      failure.value = 'No text was recognised. Choose a clearer picture or check the text recognition language.';
  } catch {
    failure.value =
      kind === 'text'
        ? 'Couldn’t read this picture. Check Text recognition in Settings and try again.'
        : 'Couldn’t add the picture. Try a smaller image and check the notes folder.';
  } finally {
    busy.value = false;
    await nextTick();
    focus();
  }
}
function paste(e: ClipboardEvent) {
  if (busy.value) return;
  const file = e.clipboardData?.files[0];
  if (file) {
    e.preventDefault();
    void add('picture', file);
    return;
  }
  const table = pastedTable(e.clipboardData?.getData('text/plain') ?? '');
  if (table) {
    e.preventDefault();
    insert(table);
  }
}
</script>
<template>
  <ModalDialog class="quick-window" title="Quick note" @close="finish()">
    <div class="stack quick">
      <textarea
        class="input"
        ref="input"
        rows="3"
        autofocus
        aria-label="Quick note text"
        placeholder="Write a thought, paste a picture or paste a table…"
        v-model="draft"
        :readonly="busy"
        @paste="paste"
        @keydown.ctrl.enter.prevent="finish()"
        @keydown.meta.enter.prevent="finish()"
      ></textarea>
      <div class="row wrap quick-tools">
        <button class="btn quiet" type="button" v-if="capture" :disabled="busy" @click="add('screenshot')">Screenshot</button>
        <button class="btn quiet" type="button" v-if="desk" :disabled="busy" @click="drawing = true">Drawing</button>
        <button class="btn quiet" type="button" :disabled="busy" @click="add('text')">Text from picture</button>
      </div>
      <p v-if="failure" role="alert">{{ failure }}</p>
      <p v-else-if="busy" role="status" class="muted">Working…</p>
      <p v-else-if="!chosen && !loading" class="muted">On first save, choose a folder for your notes.</p>
      <p v-else class="muted">Closing this window saves your note.</p>
      <div class="actions">
        <button class="btn" type="button" :disabled="busy || !draft" @click="finish(true)">Add to today</button>
        <button class="btn primary" type="button" :disabled="busy" @click="finish()">{{ draft ? 'Save note' : 'Close' }}</button>
      </div>
    </div>
  </ModalDialog>
  <DrawingDialog
    v-if="drawing && desk"
    :desk="desk"
    @close="drawing = false"
    @put="
      (item) => {
        drawing = false;
        insert(written(item).replace('\u0001', ''));
      }
    "
  />
</template>
<style scoped>
.quick-window :deep(.dialog) {
  width: min(420px, 100%);
  padding: 16px;
  gap: 8px;
}
.quick {
  gap: 7px;
}
.quick-tools {
  gap: 4px;
}
.quick-tools .btn {
  font-size: 13px;
  padding: 4px 8px;
  min-height: 28px;
}
.quick p {
  font-size: 12px;
}
.quick textarea {
  font-size: 15px;
}
textarea {
  width: 100%;
  resize: vertical;
  min-height: 78px;
  line-height: 1.55;
}
[role='alert'] {
  color: var(--danger);
}
</style>
