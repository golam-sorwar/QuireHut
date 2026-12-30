<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { Reminder } from '@/bindings/Reminder';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { blank, readTasks, shift, taskLine, today, valid } from '@/notes/board/tasks';
import { ready } from '@/notes/links/target';
import { notebook, saveNote, touched, type NoteList } from '@/notes/notebook';
import { remindTask } from '@/notes/reminders/tasks';

const props = defineProps<{ rows: number[]; revision: string }>();
const title = computed(() => `Follow up on ${props.rows.length} omitted ${props.rows.length === 1 ? 'recipient' : 'recipients'}`);
const open = ref(false),
  busy = ref(false),
  date = ref(shift(today(), 1)),
  issue = ref(''),
  result = ref('');
const canSave = computed(() => valid(date.value) && date.value >= today());
let active = true;
onBeforeUnmount(() => {
  active = false;
});

// The visible task marker is stable across retries and sorts. Neither it nor the task text contains spreadsheet fields.
async function marker() {
  const key = JSON.stringify(['letters', props.revision, [...props.rows].sort((a, b) => a - b)]);
  const bytes = new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(key)));
  const hex = Array.from(bytes.slice(0, 16), (b) => b.toString(16).padStart(2, '0')).join('');
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join('-');
}
async function save() {
  if (!open.value || busy.value || !canSave.value) return;
  busy.value = true;
  issue.value = '';
  let taskSaved = false;
  try {
    const taskId = await marker();
    const reminders = (await call('reminders', { ask: { act: 'list' } })) as Reminder[];
    if (reminders.some((r) => r.id === 'task-line-' + taskId)) {
      result.value = 'A reminder already exists for these rows. Check Notes.';
      open.value = false;
      return;
    }
    if (!active || !(await ready())) {
      issue.value = 'Save your changes in Notes first.';
      return;
    }
    // An explicit list refreshes the search index before looking for a partially saved task.
    const book = await notebook<NoteList | null>({ act: 'list' });
    if (!book && (!active || !(await notebook<NoteList | null>({ act: 'choose' })))) return;
    const found = await notebook<NoteList>({ act: 'search', query: taskId });
    if (found.unread || found.notes.length > 1 || found.deleted.length) {
      issue.value = 'Could not rule out another task. Check unreadable, copied or deleted notes.';
      return;
    }
    if (!active) return;
    const line = taskLine({ ...blank(date.value), title: title.value, taskId });
    let note: NoteFile;
    if (found.notes.length) {
      note = await notebook<NoteFile>({ act: 'read', id: found.notes[0]!.id });
      if (!active) return;
    } else {
      note = await saveNote({
        title: title.value,
        text: line + '\n',
        links: [],
        id: '',
        revision: '',
        tags: [],
        pinned: false,
        modified: 0,
      });
      touched.value++;
    }
    const matches = readTasks(note).filter((t) => t.taskId === taskId);
    if (matches.length !== 1 || matches[0]!.line !== line) {
      issue.value = 'The task has changed or has a copy. Check it in Notes.';
      return;
    }
    taskSaved = true;
    await remindTask(matches[0]!);
    result.value = 'Reminder saved in Notes.';
    open.value = false;
  } catch {
    issue.value = taskSaved
      ? 'The task was saved. The reminder could not be confirmed. Retry with the same date.'
      : 'Could not confirm the task. Check Notes and try again.';
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <span v-if="result" role="status">{{ result }}</span>
  <button v-else class="btn" type="button" aria-haspopup="dialog" @click="open = true">Review reminder</button>
  <ModalDialog v-if="open" title="Omitted recipients" @close="!busy && (open = false)">
    <strong>{{ title }}</strong>
    <p class="scroll">Rows: {{ rows.join(', ') }}</p>
    <p>Save one task and reminder in Notes. Only the count is included, not names, row numbers or the file.</p>
    <label
      >Reminder date <input v-model="date" class="input" type="date" aria-label="Reminder date" :min="today()" :disabled="busy"
    /></label>
    <p>Due once at 09:00 local time. Missed reminders appear when you open QuireHut.</p>
    <p v-if="issue" role="alert">{{ issue }}</p>
    <div class="actions">
      <button type="button" class="btn" :disabled="busy" @click="open = false">Cancel</button>
      <button type="button" class="btn primary" :disabled="busy || !canSave" @click="save">Save reminder</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.scroll {
  overflow: auto;
  max-height: 6em;
}
</style>
