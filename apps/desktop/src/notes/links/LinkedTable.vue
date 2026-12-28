<script setup lang="ts">
import { onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import ModalDialog from '@/components/ModalDialog.vue';
import { call } from '@/lib/bridge';
import { differences, readTable } from '@/lib/sendTo/linkedTable';
import { label, type Place } from './place';

const props = defineProps<{ place: Place; save: () => Promise<boolean> }>();
const emit = defineEmits<{ apply: [place: Place] }>();
const busy = ref(false),
  message = ref(''),
  changed = ref(false);
const draft = shallowRef<{ file: OpenedFile; rows: string[][]; diff: ReturnType<typeof differences> }>();
let serial = 0;
function reset() {
  serial++;
  busy.value = false;
  message.value = '';
  changed.value = false;
  draft.value = undefined;
}
watch(() => props.place.key, reset);
onBeforeUnmount(reset);
async function refresh(choose = false) {
  if (busy.value) return;
  reset();
  const mine = serial;
  const p = props.place;
  busy.value = true;
  try {
    if (!(await props.save()) || mine !== serial) return;
    const status = await call('placeStatus', { id: p.id });
    if (mine !== serial) return;
    if (!choose && status !== 'found') {
      changed.value = true;
      message.value =
        status === 'missing'
          ? 'The file is missing. The last table is still here.'
          : 'The file has changed. Choose the updated copy to compare it.';
      return;
    }
    const file = choose
      ? (await call('pickFiles', { many: false, kinds: ['file'], any: true }))[0]
      : await call('openPlace', { id: p.id });
    if (!file || mine !== serial) return;
    if (file.name !== p.name) {
      message.value = 'Choose a file called ' + p.name + '. The table has not changed.';
      changed.value = true;
      return;
    }
    const rows = await readTable(file, p.sheet, p.cells, true, p.reading);
    if (mine !== serial) return;
    const diff = differences(p, rows);
    if (!diff.length && !choose) message.value = 'The table is up to date.';
    else draft.value = { file, rows, diff };
  } catch {
    if (mine === serial) message.value = 'Could not read the selected cells. The last table is still here.';
  } finally {
    if (mine === serial) busy.value = false;
  }
}
async function apply() {
  if (!draft.value || busy.value) return;
  const { file, rows } = draft.value;
  const mine = serial;
  busy.value = true;
  try {
    const id = await call('linkFile', { handle: file.handle });
    if (mine !== serial) return;
    emit('apply', { ...props.place, id, table: rows });
    draft.value = undefined;
  } catch {
    if (mine === serial) {
      draft.value = undefined;
      message.value = 'Could not update the link. Check the file and try again.';
    }
  } finally {
    if (mine === serial) busy.value = false;
  }
}
</script>
<template>
  <div class="snapshot">
    <table :aria-label="label(place)">
      <tbody>
        <tr v-for="(row, i) in place.table" :key="i">
          <td v-for="(value, j) in row" :key="j">{{ value }}</td>
        </tr>
      </tbody>
    </table>
    <div class="row wrap">
      <button class="btn" :disabled="busy" @click="refresh()">Refresh</button>
      <span v-if="message" role="status">{{ message }}</span>
      <button class="btn" v-if="changed" :disabled="busy" @click="refresh(true)">Choose updated file</button>
    </div>
  </div>
  <Teleport to="body">
    <ModalDialog v-if="draft" title="Review table changes" @close="!busy && reset()">
      <p>{{ label(place) }}</p>
      <div class="snapshot" v-if="draft.diff.length">
        <table>
          <thead>
            <tr>
              <th>Cell</th>
              <th>Before</th>
              <th>After</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item of draft.diff" :key="item.cell">
              <th>{{ item.cell }}</th>
              <td>{{ item.previous }}</td>
              <td>{{ item.next }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-else>The values are unchanged. Link this table to the selected copy?</p>
      <div class="row wrap">
        <button class="btn" :disabled="busy" @click="reset">Cancel</button>
        <button class="btn primary" :disabled="busy" @click="apply">Update table</button>
      </div>
    </ModalDialog>
  </Teleport>
</template>
<style scoped>
.snapshot {
  max-height: 42vh;
  overflow: auto;
  max-width: 100%;
  margin-block: 6px;
  min-width: 0;
}
table {
  border-collapse: collapse;
  font-size: 13px;
  font-variant-numeric: tabular-nums;
  margin-bottom: 8px;
}
th,
td {
  border: 1px solid var(--line);
  padding: 4px 8px;
  max-width: 28ch;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
th {
  background: var(--sunken);
  text-align: left;
}
</style>
