<script setup lang="ts">
import { ref, shallowRef } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { decodeLink } from './place';
import { problem } from '../notebook';

const emit = defineEmits<{ close: []; add: [raw: string]; wiki: [] }>();
const file = shallowRef<OpenedFile>(),
  busy = ref(false),
  error = ref('');
const kind = ref<'file' | 'page' | 'cell'>('file'),
  page = ref(1),
  sheet = ref(''),
  cells = ref('');
async function choose() {
  if (busy.value) return;
  busy.value = true;
  error.value = '';
  try {
    const [picked] = await call('pickFiles', { many: false, kinds: ['file'], any: true });
    if (!picked) return;
    file.value = picked;
    kind.value = 'file';
    page.value = 1;
    sheet.value = cells.value = '';
  } catch (e) {
    error.value = problem(e) + '. Choose a different file.';
  } finally {
    busy.value = false;
  }
}
async function add() {
  const current = file.value;
  if (!current || busy.value) return;
  busy.value = true;
  error.value = '';
  try {
    const where = {
      version: 1,
      key: crypto.randomUUID(),
      id: '0'.repeat(32),
      name: current.name,
      page: kind.value === 'page' ? page.value : undefined,
      sheet: kind.value === 'cell' ? sheet.value.trim() || undefined : undefined,
      cells: kind.value === 'cell' ? cells.value.trim().toUpperCase() : undefined,
    };
    if (!decodeLink(JSON.stringify(where)) || (kind.value === 'cell' && !where.cells)) {
      error.value = 'Enter a valid page or cell, such as B7 or B7:C12.';
      return;
    }
    const id = await call('linkFile', { handle: current.handle });
    const raw = JSON.stringify({ ...where, id });
    if (!decodeLink(raw)) {
      error.value = 'Couldn’t link this place. Choose the file again.';
      return;
    }
    emit('add', raw);
  } catch (e) {
    error.value = problem(e) + '. Choose the file again.';
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <ModalDialog title="Link a place" @close="!busy && emit('close')">
    <form class="stack" @submit.prevent="add">
      <div class="row wrap">
        <button class="btn" type="button" :disabled="busy" @click="choose">Choose a file</button>
        <button class="btn quiet" type="button" :disabled="busy" @click="emit('wiki')">Link a note</button>
      </div>
      <strong v-if="file" class="name">{{ file.name }}</strong>
      <select v-if="file" class="select" aria-label="Link destination" v-model="kind" :disabled="busy">
        <option value="file">File</option>
        <option v-if="/\.(pdf|docx?|odt|rtf|pptx?)$/i.test(file.name)" value="page">Page</option>
        <option v-if="/\.(xlsx?|xlsm|ods|csv|tsv)$/i.test(file.name)" value="cell">Sheet cell or range</option>
      </select>
      <label v-if="kind === 'page'">Page <input type="number" v-model.number="page" class="input" min="1" required /></label>
      <template v-else-if="kind === 'cell'">
        <label>Sheet name <input v-model="sheet" class="input" maxlength="255" placeholder="First sheet" /></label>
        <label>Cell or range <input v-model="cells" class="input" placeholder="B7 or B7:C12" required /></label>
      </template>
      <p v-if="error" role="alert">{{ error }}</p>
      <div class="actions">
        <button type="button" class="btn" :disabled="busy" @click="emit('close')">Cancel</button>
        <button class="btn primary" type="submit" :disabled="!file || busy">Add link</button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
form {
  gap: 12px;
}
.name {
  overflow-wrap: anywhere;
}
label {
  display: grid;
  gap: 4px;
}
</style>
