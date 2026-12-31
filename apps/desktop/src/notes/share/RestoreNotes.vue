<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef } from 'vue';
import type { BackupChoice } from '@/bindings/BackupChoice';
import type { BackupEntry } from '@/bindings/BackupEntry';
import type { OpenedFile } from '@/bindings/OpenedFile';
import ModalDialog from '@/components/ModalDialog.vue';
import { asError, call } from '@/lib/bridge';
import { check } from '../reminders/schedule';
import { notebook, problem } from '../notebook';

/** Puts a backup back into the notebook. Nothing changes before a person has seen what is new and what differs. */
interface Preview {
  token: string;
  entries: BackupEntry[];
  unread: number;
  missing: number;
  leftOut: number;
}
interface Restored {
  token: string;
  count: { notes: number; files: number; both: number; reminders: number };
  remindersFailed: boolean;
}
const props = defineProps<{ book: string; save: () => Promise<boolean> }>();
const emit = defineEmits<{ started: []; changed: [] }>();
const step = ref<'choose' | 'preview' | 'result' | 'undo' | ''>('');
const preview = shallowRef<Preview>();
const batch = shallowRef<Restored>();
const choices = ref<Record<string, BackupChoice>>({});
const busy = ref(''),
  error = ref(''),
  status = ref(''),
  limit = ref(80);
let file: OpenedFile | undefined;
const amount = (n: number, noun: string) => n + ' ' + noun + (n === 1 ? '' : 's');
const having = (state: BackupEntry['state']) => preview.value?.entries.filter((e) => e.state === state) ?? [];
const added = computed(() => having('new'));
const same = computed(() => having('same').length);
const differ = computed(() => having('conflict'));
const kinds = {
  note: 'Note',
  picture: 'Picture',
  attachment: 'Attached file',
  apiProject: 'API project',
  reminders: 'Reminders',
} as const;
const nameOf = (e: BackupEntry) => (e.kind === 'reminders' ? 'Reminders' : e.title || e.name.replace(/^[^/]*\//, ''));
const chosen = (e: BackupEntry): BackupChoice => choices.value[e.name] ?? 'keepBoth';
const all = computed({
  get: () => {
    const [first, ...rest] = differ.value.map(chosen);
    return first && rest.every((c) => c === first) ? first : '';
  },
  set: (choice: BackupChoice | '') => {
    if (choice) choices.value = Object.fromEntries(differ.value.map((e) => [e.name, choice]));
  },
});
const useful = computed(() => added.value.length > 0 || differ.value.some((e) => chosen(e) !== 'keepCurrent'));

function release() {
  if (file?.handle) void call('forget', { handles: [file.handle] }).catch(() => undefined);
  file = undefined;
  if (preview.value) void notebook({ act: 'closeRestore' }).catch(() => undefined);
  preview.value = undefined;
}
onBeforeUnmount(release);
function open(undo = false) {
  if (busy.value) return;
  release();
  step.value = undo ? 'undo' : 'choose';
  error.value = status.value = '';
}
function close() {
  if (busy.value) return;
  release();
  step.value = '';
}
async function run(words: string, action: () => Promise<void>) {
  if (busy.value) return;
  error.value = '';
  busy.value = words;
  try {
    await action();
  } catch (e) {
    error.value =
      asError(e).code === 'inputChanged' ? 'The notebook or the backup changed. Review the backup again.' : problem(e);
  } finally {
    busy.value = '';
  }
}
async function look() {
  preview.value = undefined;
  choices.value = {};
  limit.value = 80;
  if (!file) return;
  preview.value = await notebook<Preview>({ act: 'previewRestore', book: props.book, handle: file.handle });
  step.value = 'preview';
}
const choose = () =>
  run('Checking the backup…', async () => {
    const [picked] = await call('pickFiles', { many: false, kinds: ['file'], only: ['zip'] });
    if (!picked?.handle) return;
    release();
    file = picked;
    await look();
  });
const again = () => run('Checking the backup…', look);
const apply = () =>
  run('Restoring…', async () => {
    const plan = preview.value;
    if (!plan || !useful.value) return;
    if (!(await props.save())) {
      error.value = 'Save the current note before continuing.';
      return;
    }
    const picked = Object.fromEntries(differ.value.map((e) => [e.name, chosen(e)]));
    // The plan is used up, whatever comes of it.
    preview.value = undefined;
    let done: Restored;
    emit('started');
    try {
      done = await notebook<Restored>({ act: 'restoreBackup', token: plan.token, choices: picked });
    } catch (e) {
      // The list of notes says when something could not be put back.
      batch.value = undefined;
      await changed();
      throw e;
    }
    batch.value = done;
    const { notes, files, both, reminders } = done.count;
    status.value =
      'Restored ' +
      [amount(notes, 'note'), amount(files, 'other file'), amount(reminders, 'reminder')].join(', ') +
      '.' +
      (both ? ' Kept both versions of ' + both + '.' : '') +
      (done.remindersFailed ? ' The reminders could not be restored. Check the reminder list and restore again.' : '');
    step.value = 'result';
    await changed();
  });
const undo = () =>
  run('Undoing…', async () => {
    if (!batch.value) return;
    if (!(await props.save())) {
      error.value = 'Save the current note before continuing.';
      return;
    }
    const { remindersLeft: left } = await notebook<{ remindersLeft: number }>({ act: 'undoRestore', token: batch.value.token });
    batch.value = undefined;
    status.value =
      'The notebook is as it was before' +
      (left ? ', except for ' + amount(left, 'reminder') + ' that changed since the restore and stayed' : '') +
      '. Restored notes are in Deleted.';
    step.value = 'result';
    await changed();
  });
async function changed() {
  emit('changed');
  await check().catch(() => undefined);
}
defineExpose({ open, batch });
</script>
<template>
  <ModalDialog v-if="step" :title="step === 'undo' ? 'Undo restore' : 'Restore a backup'" @close="close">
    <div class="stack contents" :aria-busy="!!busy">
      <template v-if="step === 'choose'">
        <p>Choose a ZIP file that was saved with Back up notebook. You see what is in it before anything changes.</p>
        <p class="muted">Nothing in this notebook is replaced unless you choose that. The ZIP stays as it is.</p>
        <p v-if="batch">Restoring again replaces the option to undo your last restore.</p>
      </template>
      <template v-else-if="step === 'preview' && preview">
        <strong>{{ added.length }} to add · {{ same }} already here · {{ differ.length }} different</strong>
        <p v-if="preview.leftOut || preview.unread || preview.missing">
          <span v-if="preview.leftOut"
            >{{ amount(preview.leftOut, 'file') }} in the ZIP cannot be used and will be left out.
          </span>
          <span v-if="preview.unread || preview.missing"
            >When this backup was made, {{ amount(preview.unread + preview.missing, 'file') }} could not be read or found.</span
          >
        </p>
        <template v-if="differ.length">
          <p>These are different here. Keep both is the usual choice: the one from the backup comes beside yours.</p>
          <label v-if="differ.length > 1" class="row"
            >For all
            <select class="input" v-model="all" :disabled="!!busy" aria-label="For all">
              <option value="" disabled>Different choices</option>
              <option value="keepBoth">Keep both</option>
              <option value="keepCurrent">Keep the one here</option>
              <option value="useBackup">Use the backup</option>
            </select>
          </label>
          <div class="scroll items" tabindex="0" aria-label="What is different">
            <label v-for="entry in differ.slice(0, limit)" :key="entry.name" class="entry">
              <span
                ><strong>{{ nameOf(entry) }}</strong
                ><span class="muted">{{ kinds[entry.kind] }}</span></span
              >
              <select
                class="input"
                :aria-label="'What to do with ' + nameOf(entry)"
                :value="chosen(entry)"
                :disabled="!!busy"
                @change="choices[entry.name] = ($event.target as HTMLSelectElement).value as BackupChoice"
              >
                <option value="keepBoth">
                  {{ entry.kind === 'reminders' ? 'Keep these, add missing ones' : 'Keep both' }}
                </option>
                <option value="keepCurrent">Keep the one here</option>
                <option value="useBackup">Use the backup</option>
              </select>
            </label>
            <button v-if="limit < differ.length" class="btn" type="button" @click="limit += 80">Show more</button>
          </div>
          <p class="muted">
            With Use the backup, the words that are here now go into the version history of the note. Other files go to the
            Deleted folder.
          </p>
        </template>
        <details v-if="added.length">
          <summary>What is added</summary>
          <div class="scroll items" tabindex="0" aria-label="What is added">
            <p v-for="entry in added.slice(0, limit)" :key="entry.name">
              {{ nameOf(entry) }} <span class="muted">{{ kinds[entry.kind] }}</span>
            </p>
            <button v-if="limit < added.length" class="btn" type="button" @click="limit += 80">Show more</button>
          </div>
        </details>
        <p v-if="!added.length && !differ.length">Everything in this backup is already here.</p>
      </template>
      <p v-else-if="step === 'undo' && batch">
        Take back your last restore? Notes that were added move to Deleted. Notes that were replaced get their earlier words back.
        Pictures and attached files stay. If a restored note changed since, undo is unavailable. Reminders that changed since stay
        as they are.
      </p>
      <p v-else-if="step === 'result'" role="status">{{ status }}</p>
      <p v-if="busy" role="status">{{ busy }}</p>
      <p v-if="error" role="alert">{{ error }}</p>
      <div class="actions">
        <button class="btn" type="button" :disabled="!!busy" @click="close">{{ step === 'result' ? 'Close' : 'Cancel' }}</button>
        <button v-if="step === 'choose'" class="btn primary" type="button" :disabled="!!busy" @click="choose">
          Choose a ZIP…
        </button>
        <button
          v-if="step === 'preview' && preview"
          class="btn primary"
          type="button"
          :disabled="!!busy || !useful"
          @click="apply"
        >
          Restore
        </button>
        <button v-else-if="step === 'preview'" class="btn primary" type="button" :disabled="!!busy" @click="again">
          Review again
        </button>
        <button v-if="step === 'result' && batch" class="btn" type="button" @click="open(true)">Undo restore</button>
        <button v-if="step === 'undo'" class="btn" type="button" :disabled="!!busy" @click="undo">Take back the restore</button>
      </div>
    </div>
  </ModalDialog>
</template>
<style scoped>
.contents {
  gap: 12px;
  overflow-wrap: anywhere;
}
.items {
  max-height: 34vh;
}
.entry {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding-block: 8px;
  border-bottom: 1px solid var(--line);
}
.entry > span {
  display: grid;
  min-width: 0;
}
.entry .input,
.row .input {
  width: auto;
  flex: none;
}
.muted {
  font-size: 13px;
}
[role='alert'] {
  color: var(--danger);
}
</style>
