<script setup lang="ts">
import { ref, shallowRef } from 'vue';
import { asError, call } from '@/lib/bridge';
import ModalDialog from '@/components/ModalDialog.vue';
import { notebook, problem } from '../notebook';

interface Preview {
  token: string;
  notes: { title: string; modified: number; tags: string[]; pictures: number; links: number }[];
  skipped: string[];
}
const props = defineProps<{ save: () => Promise<boolean> }>();
const emit = defineEmits<{ changed: [] }>();
const step = ref<'choose' | 'preview' | 'result' | 'undo' | ''>('');
const preview = shallowRef<Preview>();
const batch = shallowRef<{ token: string; count: number }>();
const busy = ref(false),
  error = ref(''),
  status = ref(''),
  limit = ref(80);
const amount = (n: number, noun: string) => n + ' ' + noun + (n === 1 ? '' : 's');
function open(undo = false) {
  if (busy.value) return;
  step.value = undo ? 'undo' : 'choose';
  preview.value = undefined;
  error.value = status.value = '';
  limit.value = 80;
}
function close() {
  if (busy.value) return;
  step.value = '';
  preview.value = undefined;
}
async function run(action: () => Promise<void>) {
  if (busy.value) return;
  error.value = '';
  busy.value = true;
  try {
    await action();
  } catch (e) {
    error.value = problem(e) + '. Check the files and try again.';
  } finally {
    busy.value = false;
  }
}
/** What a folder holds besides notes, such as videos, is not looked at. */
const readable = 'docx xlsx xlsm ods csv tsv pptx pdf html htm txt md json enex zip'.split(' ');
function choose(folder = false) {
  void run(async () => {
    const picked = folder
      ? await call('pickInputFolder', { recursive: true, only: readable }).catch((e) => {
          if (asError(e).code !== 'unsupportedFormat') throw e;
          error.value = 'This folder has no files that can become notes.';
          return [];
        })
      : await call('pickFiles', { many: true, kinds: ['file'], any: true });
    if (!picked.length) return;
    preview.value = await notebook<Preview>({ act: 'previewImport', handles: picked.map((f) => f.handle).filter(Boolean) });
    step.value = 'preview';
    limit.value = 80;
  });
}
function apply(undo = false) {
  void run(async () => {
    if (!(await props.save())) {
      error.value = 'Save the current note before continuing.';
      return;
    }
    if (undo && batch.value) {
      const removed = await notebook<number>({ act: 'undoImport', token: batch.value.token });
      status.value = 'Moved ' + amount(removed, 'imported note') + ' to Deleted.';
      batch.value = undefined;
    } else if (!undo && preview.value?.notes.length) {
      const imported = await notebook<{ token: string; count: number }>({ act: 'import', token: preview.value.token });
      batch.value = imported;
      status.value = 'Imported ' + amount(imported.count, 'note') + '.';
    } else return;
    preview.value = undefined;
    step.value = 'result';
    emit('changed');
  });
}
defineExpose({ open, batch });
</script>
<template>
  <ModalDialog v-if="step" :title="step === 'undo' ? 'Undo import' : 'Import notes'" @close="close">
    <div class="stack contents" :aria-busy="busy">
      <template v-if="step === 'choose'">
        <p>
          Choose Word, Excel, PowerPoint, PDF, HTML, text, CSV or Markdown files. Each one becomes a note. Exports from Notion
          (Markdown), Google Keep (JSON) and Evernote (ENEX) work too. Files can be in a ZIP file or in a folder. Import up to
          2,000 notes and 32 MiB at a time.
        </p>
        <p class="muted">Review the notes before adding copies to this notebook. Your exports stay unchanged.</p>
        <p v-if="batch">Starting a new import replaces the option to undo your last import.</p>
      </template>
      <template v-else-if="step === 'preview' && preview">
        <strong>{{ amount(preview.notes.length, 'note') }} to add · {{ preview.skipped.length }} left out</strong>
        <div class="scroll items" tabindex="0" aria-label="Import preview">
          <template v-if="preview.skipped.length">
            <h3>Left out</h3>
            <p v-for="(reason, i) in preview.skipped.slice(0, limit)" :key="i">{{ reason }}</p>
          </template>
          <div v-for="(n, i) in preview.notes.slice(0, limit)" :key="i" class="entry">
            <strong>{{ n.title || 'Untitled' }}</strong>
            <span class="muted"
              >{{ n.modified ? new Date(n.modified).toLocaleDateString() + ' · ' : '' }}{{ amount(n.pictures, 'picture') }} ·
              {{ amount(n.links, 'link') }}</span
            >
            <span v-if="n.tags.length" class="muted">{{ n.tags.join(', ') }}</span>
          </div>
          <button
            v-if="limit < Math.max(preview.skipped.length, preview.notes.length)"
            class="btn"
            type="button"
            @click="limit += 80"
          >
            Show more
          </button>
        </div>
      </template>
      <template v-else-if="step === 'undo' && batch">
        <p>
          Remove {{ amount(batch.count, 'note') }} from your last import? The notes move to Deleted. Their pictures stay available
          for Restore. If an imported note changed, undo is unavailable.
        </p>
      </template>
      <p v-else role="status">{{ status }}</p>
      <p role="status" v-if="busy">Working…</p>
      <p role="alert" v-if="error">{{ error }}</p>
      <div class="actions">
        <button class="btn" type="button" :disabled="busy" @click="close">{{ step === 'result' ? 'Close' : 'Cancel' }}</button>
        <button class="btn" v-if="step === 'choose'" type="button" :disabled="busy" @click="choose(true)">Choose a folder</button>
        <button class="btn primary" v-if="step === 'choose'" type="button" :disabled="busy" @click="choose()">
          Choose files
        </button>
        <button
          class="btn primary"
          v-if="step === 'preview' && preview"
          type="button"
          :disabled="busy || !preview.notes.length"
          @click="apply()"
        >
          Import {{ amount(preview.notes.length, 'note') }}
        </button>
        <button class="btn" v-if="step === 'result' && batch" type="button" @click="open(true)">Undo import</button>
        <button class="btn" v-if="step === 'undo'" type="button" :disabled="busy" @click="apply(true)">
          Remove imported notes
        </button>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
.contents {
  gap: 16px;
  overflow-wrap: anywhere;
}
.items {
  max-height: 42vh;
}
.entry {
  display: grid;
  gap: 4px;
  padding-block: 8px;
  border-bottom: 1px solid var(--line);
}
.entry .muted {
  font-size: 13px;
}
[role='alert'] {
  color: var(--danger);
}
</style>
