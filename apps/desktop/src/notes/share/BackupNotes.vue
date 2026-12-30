<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { asError, call } from '@/lib/bridge';
import { bytes } from '@/lib/format';
import { notebook, problem, type NoteList } from '../notebook';
import { folderOf } from '../organize';

interface Preview {
  token: string;
  folder: string;
  notes: number;
  pictures: number;
  bytes: number;
  unread: number;
  missing: number;
  names: string[];
}
const props = defineProps<{ book: string; blocked: boolean }>();
const emit = defineEmits<{ close: [] }>();
const preview = shallowRef<Preview>();
const folders = ref<string[]>([]);
const chosen = ref('');
const busy = ref(''),
  error = ref(''),
  saved = ref('');
const limit = ref(80);
const amount = (n: number, noun: string) => n + ' ' + noun + (n === 1 ? '' : 's');
let gone = false;
onBeforeUnmount(() => (gone = true));
onMounted(review);
async function review() {
  if (busy.value || props.blocked) return;
  error.value = '';
  busy.value = 'Checking saved notes…';
  try {
    const book = await notebook<NoteList>({ act: 'list' });
    if (gone) return;
    folders.value = [...new Set(book.notes.map(folderOf).filter(Boolean))].sort((a, b) => a.localeCompare(b));
    preview.value = await notebook<Preview>({
      act: 'previewBackup',
      book: props.book,
      ...(chosen.value ? { folder: chosen.value } : {}),
    });
    limit.value = 80;
  } catch (e) {
    error.value = asError(e).code === 'inputChanged' ? 'Open the notebook folder again.' : problem(e);
  } finally {
    busy.value = '';
  }
}
async function save() {
  const plan = preview.value;
  if (busy.value || props.blocked || !plan?.notes) return;
  busy.value = 'Choosing where to save…';
  try {
    const choice = await call('pickSave', { name: plan.folder + '-backup.zip' });
    if (!choice || gone || props.blocked) return;
    busy.value = 'Checking the files and saving the ZIP…';
    await notebook({ act: 'backup', token: plan.token, grant: choice.grant });
    saved.value = choice.name;
  } catch (e) {
    preview.value = undefined;
    const { code } = asError(e);
    error.value =
      code === 'destinationExists'
        ? 'That name is taken. Review the notes again and choose a new name.'
        : code === 'inputChanged'
          ? 'The notebook changed. Review the notes again before saving.'
          : problem(e);
  } finally {
    busy.value = '';
  }
}
</script>
<template>
  <ModalDialog title="Back up notebook" @close="!busy && emit('close')">
    <div class="stack backup" :aria-busy="!!busy">
      <template v-if="saved">
        <p role="status">Saved {{ saved }}.</p>
        <p>To use the copy, unzip it into an empty folder and choose File → Open Markdown folder.</p>
      </template>
      <p v-else-if="blocked" role="alert">Close this window and save your changes before backing up.</p>
      <template v-else-if="preview">
        <label v-if="folders.length"
          >Export
          <select class="input" aria-label="Notes to export" v-model="chosen" :disabled="!!busy" @change="review">
            <option value="">The whole notebook</option>
            <option v-for="name of folders" :key="name" :value="name">{{ name }}</option>
          </select>
        </label>
        <strong
          >{{ chosen ? chosen + ' · ' : '' }}{{ preview.folder }} · {{ amount(preview.notes, 'note') }} ·
          {{ amount(preview.pictures, 'picture') }} · {{ bytes(preview.bytes) }}</strong
        >
        <details v-if="preview.notes">
          <summary>Saved Markdown files</summary>
          <div class="scroll names" tabindex="0" aria-label="Files in the backup">
            <p v-for="name in preview.names.slice(0, limit)" :key="name">{{ name }}</p>
            <button v-if="limit < preview.names.length" type="button" class="btn" @click="limit += 80">Show more</button>
          </div>
        </details>
        <p v-else>There are no saved notes to back up.</p>
        <p v-if="preview.unread || preview.missing" role="alert">
          <span v-if="preview.unread">Left out: {{ amount(preview.unread, 'unreadable or unsafe Markdown file') }}. </span>
          <span v-if="preview.missing">Left out: {{ amount(preview.missing, 'missing or unusable notebook picture') }}.</span>
        </p>
        <p>
          The ZIP keeps each saved note as written, including its links. It includes pictures added to the text and stored by
          Notes. Linked files are not copied. Their links may not work on another computer.
          {{ chosen ? ' Only the notes in the chosen folder and their pictures go in.' : '' }}
        </p>
        <p>Deleted notes, previous versions, drafts, reminders, files starting with a dot and other folders stay out.</p>
        <p class="muted">The ZIP is not encrypted. Choose a new name outside the notebook. Existing files are never replaced.</p>
      </template>
      <p v-if="busy" role="status">{{ busy }}</p>
      <p v-if="error" role="alert">{{ error }}</p>
      <div class="actions">
        <button type="button" class="btn" :disabled="!!busy" @click="emit('close')">{{ saved ? 'Close' : 'Cancel' }}</button>
        <button v-if="!saved && preview?.notes" class="btn primary" type="button" :disabled="!!busy || blocked" @click="save">
          Save ZIP…
        </button>
        <button v-else-if="error && !blocked" class="btn primary" type="button" :disabled="!!busy" @click="review">
          Review again
        </button>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
.backup {
  gap: var(--gap-3);
  overflow-wrap: anywhere;
}
.names {
  max-height: 16vh;
}
[role='alert'] {
  color: var(--danger);
}
</style>
