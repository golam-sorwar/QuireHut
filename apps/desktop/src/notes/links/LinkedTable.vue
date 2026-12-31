<script setup lang="ts">
import { onBeforeUnmount, onDeactivated, ref, shallowRef, watch } from 'vue';
import type { LinkedDifference } from '@/bindings/LinkedDifference';
import type { LinkedSnapshot } from '@/bindings/LinkedSnapshot';
import type { OpenedFile } from '@/bindings/OpenedFile';
import ChangeTable from '@/components/linked/ChangeTable.vue';
import EarlierValues from '@/components/linked/EarlierValues.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { useVisible } from '@/lib/shortcuts';
import { bounds, fits, readTable, tableSource } from '@/lib/sendTo/linkedTable';
import { compareRows, isSame, keepValues } from '@/lib/sendTo/snapshots';
import { settings } from '@/lib/store';
import { label, type Place } from './place';

const props = defineProps<{
  place: Place;
  save: () => Promise<boolean>;
  disabled?: boolean;
  prepare?: (rows: string[][]) => string[][];
}>();
const emit = defineEmits<{ apply: [place: Place] }>();
const visible = useVisible();
const busy = ref(false),
  message = ref(''),
  changed = ref(false),
  kept = ref(0),
  /** The earlier values could not be kept. The person can still go on. */
  unkept = ref(false);
const draft = shallowRef<{
  /** Absent for earlier values, which need no file. */
  file?: OpenedFile;
  next: Place;
  picked: boolean;
  raw: string;
  diff: LinkedDifference;
}>();
const compared = (rows: string[][]) => {
  if (!fits(props.place.cells, rows) || !fits(props.place.cells, props.place.table))
    throw new Error('Check the linked table size.');
  return compareRows(props.place.table, rows);
};
let serial = 0;
function release(file: OpenedFile) {
  void call('forget', { handles: [file.handle] }).catch(() => {});
}
function reset() {
  serial++;
  busy.value = false;
  message.value = '';
  changed.value = false;
  unkept.value = false;
  if (draft.value?.file) release(draft.value.file);
  draft.value = undefined;
}
// Saving can recreate the same link. Undo can restore different cells under the same key.
watch([() => JSON.stringify(props.place), () => props.disabled, visible], reset, { flush: 'sync' });
onDeactivated(reset);
onBeforeUnmount(reset);
async function refresh(action: 'refresh' | 'updated' | 'switch' = 'refresh') {
  if (busy.value || props.disabled || !visible.value) return;
  reset();
  const mine = serial;
  const p = props.place;
  const picked = action !== 'refresh';
  let file: OpenedFile | undefined;
  busy.value = true;
  try {
    if (!(await props.save()) || mine !== serial) return;
    if (picked) {
      [file] = await call('pickFiles', { many: false, kinds: ['file'], only: ['csv', 'tsv', 'xlsx', 'xlsm', 'ods'] });
    } else {
      const status = await call('placeStatus', { id: p.id });
      if (mine !== serial) return;
      if (status !== 'found') {
        changed.value = true;
        message.value =
          status === 'missing'
            ? 'The file is missing. The last table is still here.'
            : 'The file has changed. Choose the updated copy to compare it.';
        return;
      }
      file = await call('openPlace', { id: p.id });
    }
    if (!file || mine !== serial) return;
    if (action !== 'switch' && file.name !== p.name) {
      message.value = 'Choose a file called ' + p.name + ' or use Change source.';
      changed.value = true;
      return;
    }
    const source = tableSource(p, file.name);
    if (!source || file.error) {
      message.value = 'Choose a readable file of the same format with the same sheet and cells.';
      return;
    }
    const raw = await readTable(file, source.sheet, source.cells, true, source.reading);
    if (mine !== serial) return;
    const rows = props.prepare?.(raw) ?? raw;
    const diff = compared(rows);
    if (isSame(diff) && !picked) message.value = 'The table is up to date.';
    else {
      draft.value = { file, next: { ...source, table: rows }, picked, raw: JSON.stringify(raw), diff };
      file = undefined;
    }
  } catch {
    if (mine === serial) message.value = 'Could not read the selected cells. The last table is still here.';
  } finally {
    if (file) release(file);
    if (mine === serial) busy.value = false;
  }
}
/** Shows what going back would change. The link itself stays, so the file can be compared again later. */
function goBack(snapshot: LinkedSnapshot) {
  if (busy.value || props.disabled || !visible.value) return;
  reset();
  try {
    const diff = compared(snapshot.rows);
    if (isSame(diff)) message.value = 'The table has these values now.';
    else
      draft.value = { next: { ...props.place, table: snapshot.rows }, picked: false, raw: JSON.stringify(snapshot.rows), diff };
  } catch {
    message.value = 'These earlier values are for another number of cells.';
  }
}
/** Keeps the values that are about to be replaced. Answers whether to go on. */
async function keepCurrent() {
  if (unkept.value) return true;
  const { key, name, sheet, cells, table } = props.place;
  try {
    if (await keepValues(key, { name, sheet, cells }, table!)) kept.value++;
    return true;
  } catch {
    return false;
  }
}
async function apply() {
  if (!draft.value || busy.value || props.disabled || !visible.value) return;
  const { file, next, raw, picked, diff } = draft.value;
  const mine = serial;
  busy.value = true;
  let stay = false;
  try {
    if (file) {
      const rows = await readTable(file, next.sheet, next.cells, true, next.reading);
      if (mine !== serial) return;
      if (JSON.stringify(rows) !== raw) {
        message.value = 'The file changed during review. Compare the cells again.';
        return;
      }
      if (!picked && (await call('placeStatus', { id: next.id })) !== 'found') throw Error();
    }
    if (!isSame(diff) && !(await keepCurrent())) {
      if (mine === serial) unkept.value = stay = true;
      return;
    }
    if (mine !== serial) return;
    const id = picked && file ? await call('linkFile', { handle: file.handle }) : next.id;
    if (mine !== serial) return;
    if (!isSame(diff) || id !== props.place.id || next.name !== props.place.name) emit('apply', { ...next, id });
    else message.value = 'The table is up to date.';
  } catch {
    if (mine === serial) message.value = 'Could not update the link. Check the file and try again.';
  } finally {
    if (mine === serial) {
      if (!stay) {
        if (file) release(file);
        draft.value = undefined;
      }
      busy.value = false;
    }
  }
}
</script>
<template>
  <div class="snapshot">
    <table :aria-label="label(place)">
      <caption>
        Linked spreadsheet ·
        {{
          label(place)
        }}
      </caption>
      <tbody>
        <tr v-for="(row, i) in place.table" :key="i">
          <td v-for="(value, j) in row" :key="j">{{ value }}</td>
        </tr>
      </tbody>
    </table>
    <div class="row wrap">
      <button class="btn" :disabled="busy || disabled" @click="refresh()">Refresh</button>
      <button class="btn" :disabled="busy || disabled" @click="refresh('switch')">Change source</button>
      <span v-if="message" role="status">{{ message }}</span>
      <button class="btn" v-if="changed" :disabled="busy || disabled" @click="refresh('updated')">Choose updated file</button>
    </div>
    <EarlierValues :link="place.key" :kept="kept" :disabled="busy || disabled" @choose="goBack" />
  </div>
  <Teleport to="body">
    <ModalDialog
      v-if="draft"
      :title="draft.file ? 'Review table changes' : 'Go back to earlier values'"
      @close="!busy && reset()"
    >
      <p>Current: {{ label(place) }}</p>
      <p v-if="draft.picked">Selected: {{ label(draft.next) }}</p>
      <p class="hint">
        {{ plural(draft.next.table!.length, 'row') }} × {{ plural(draft.next.table![0]!.length, 'column') }} · Displayed text only
      </p>
      <p v-if="draft.raw !== JSON.stringify(draft.next.table)" class="hint">
        Tabs, line breaks or unsupported characters were adjusted for the document.
      </p>
      <ChangeTable v-if="!isSame(draft.diff)" :difference="draft.diff" :at="bounds(place.cells)!" />
      <p v-else>The values are unchanged. Link this table to the selected copy?</p>
      <p v-if="!draft.file" class="hint">The link stays. Choose Refresh to compare with the file again.</p>
      <p v-if="!settings.keepRecents" class="hint">Recent files are off, so the values from before are not kept here.</p>
      <p v-if="unkept" role="alert">The values from before can’t be kept on this computer. Nothing has changed yet.</p>
      <div class="row wrap">
        <button class="btn" :disabled="busy" @click="reset">Cancel</button>
        <button class="btn primary" :disabled="busy" @click="apply">
          {{ unkept ? 'Update without keeping them' : draft.file ? 'Update table' : 'Go back' }}
        </button>
      </div>
    </ModalDialog>
  </Teleport>
</template>
<style scoped>
.snapshot {
  max-height: 42vh;
  overflow: auto;
  max-width: 100%;
  margin-block: 4px;
  min-width: 0;
}
caption {
  text-align: left;
  overflow-wrap: anywhere;
  padding-block-end: 4px;
}
table {
  border-collapse: collapse;
  font-size: 13px;
  font-variant-numeric: tabular-nums;
  margin-bottom: 8px;
}
td {
  border: 1px solid var(--line);
  padding: 4px 8px;
  max-width: 28ch;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
