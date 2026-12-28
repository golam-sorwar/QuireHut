<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { notify } from '@/lib/store';
import { marks, splitTexts, withoutRepeats } from './tidy';
import type { Edit } from './edit';
/** Splits a column of text, or takes repeated rows out of a selection. Both say what they will do before they change anything. */
type Cell = [kind: string, raw: string, formula: string | null];
const props = defineProps<{
  mode: 'Split text' | 'Remove duplicates';
  address: string;
  rows: number;
  columns: number;
  /** Where the selection starts in the grid. */
  at: { row: number; column: number };
  heading: number;
  names: string[];
  /** The state of the workbook that the cells were read from. */
  revision: number;
  /** Whether hidden columns lie in the selection. */
  hidden: boolean;
  busy: boolean;
  read: (row: number, column: number, rows: number, columns: number) => Promise<Cell[][]>;
  /** Writes parts beside the column, also past the last one. */
  put: (parts: string[][]) => Promise<boolean>;
  change: (edits: Edit[]) => Promise<boolean>;
}>();
const emit = defineEmits<{ close: [] }>();
const mark = ref<string>(','),
  own = ref(''),
  heading = ref(false),
  keys = ref<number[]>([]),
  preview = ref<string[][]>(),
  found = ref<{ gone: number; edits: Edit[] }>(),
  error = ref(''),
  done = ref(''),
  working = ref(false);
let parts: string[][] = [];
watch(
  () => [props.mode, props.address, mark.value, own.value, heading.value, keys.value.join(), props.revision, props.hidden],
  () => {
    // What was read before may not be in the cells any more.
    preview.value = found.value = undefined;
    error.value = '';
  },
);
watch(
  () => [props.mode, props.address],
  () => {
    done.value = '';
    keys.value = Array.from({ length: props.columns }, (_, i) => i);
    // A heading is only skipped when more rows are selected with it.
    heading.value = props.at.row === props.heading && props.rows > 1;
  },
  { immediate: true },
);
const skipped = computed(() => (heading.value ? 1 : 0));
async function perform(fn: () => Promise<void>) {
  if (working.value) return;
  working.value = true;
  error.value = done.value = '';
  try {
    await fn();
  } catch (e) {
    error.value = e instanceof Error ? e.message : 'The cells could not be read.';
  } finally {
    working.value = false;
  }
}
const inspect = () =>
  perform(async () => {
    const rows = props.rows - skipped.value,
      row = props.at.row + skipped.value;
    if (rows * props.columns > 10000) throw Error('Choose up to 10,000 cells.');
    if (rows < 1) throw Error('Select the rows below the heading too.');
    if (props.mode === 'Split text') {
      if (props.columns !== 1) throw Error('Select cells of one column.');
      const cells = await props.read(row, props.at.column, rows, 1);
      if (cells.some(([c]) => c![2])) throw Error('These cells have formulas. Paste their values first, with Paste special.');
      parts = splitTexts(
        cells.map(([c]) => c![1]),
        mark.value === 'own' ? own.value : mark.value,
      );
      const most = Math.max(...parts.map((p) => p.length));
      if (most === 1) return void (done.value = 'Nothing to split. Choose another character.');
      if (most > 50) throw Error('A text has more than 50 parts. Choose another character.');
      parts = parts.map((p) => [...p, ...Array.from({ length: most - p.length }, () => '')]);
      const beside = await props.read(row, props.at.column + 1, rows, most - 1);
      if (beside.some((line) => line.some((c) => c[1] || c[2])))
        throw Error(`The ${most - 1 === 1 ? 'column' : most - 1 + ' columns'} to the right must be empty. Insert columns first.`);
      preview.value = parts.slice(0, 5);
    } else {
      if (props.hidden) throw Error('Show the hidden columns first, so that each row stays together.');
      const cells = await props.read(row, props.at.column, rows, props.columns);
      const result = withoutRepeats(
        cells.map((line) => line.map(([kind, raw, formula]) => ({ kind, raw, formula }))),
        keys.value,
        { row, column: props.at.column },
      );
      if (result.gone) found.value = result;
      else done.value = 'No row is there twice.';
    }
  });
const apply = () =>
  perform(async () => {
    if (preview.value) {
      if (!(await props.put(heading.value ? [[], ...parts] : parts))) return;
      notify('The text is split. Undo joins it again.');
    } else if (found.value) {
      const { gone, edits } = found.value;
      if (!(await props.change(edits))) return;
      notify(
        gone === 1 ? 'Removed 1 row. Undo brings it back.' : `Removed ${gone.toLocaleString()} rows. Undo brings them back.`,
      );
    }
    emit('close');
  });
</script>
<template>
  <SidePanel size="sheet" :title="mode" @close="emit('close')">
    <form class="stack" @submit.prevent="inspect">
      <strong>{{ address }}</strong>
      <template v-if="mode === 'Split text'">
        <label class="stack"
          >Split at
          <select class="select" v-model="mark">
            <option v-for="(name, id) in marks" :key="id" :value="id">{{ name }}</option>
          </select>
        </label>
        <input v-if="mark === 'own'" class="input" maxlength="8" required aria-label="Own character" v-model="own" />
      </template>
      <fieldset v-else class="stack">
        <legend>Rows are the same when these are</legend>
        <label v-for="i in Math.min(columns, 50)" :key="i" class="row"
          ><input type="checkbox" :value="i - 1" v-model="keys" /> {{ names[i - 1] }}</label
        >
      </fieldset>
      <label class="row"><input type="checkbox" v-model="heading" /> The first row is a heading</label>
      <p v-if="mode === 'Remove duplicates'" class="hint">
        The first of equal rows stays. Only the selected cells move up, so select whole rows of a table.
      </p>
      <button class="btn" :disabled="busy || working"><AppIcon name="search" :size="16" />Preview</button>
      <template v-if="preview">
        <table>
          <tr v-for="(line, i) in preview" :key="i">
            <td v-for="(part, j) in line" :key="j">{{ part }}</td>
          </tr>
        </table>
      </template>
      <p v-if="found" role="status">{{ found.gone.toLocaleString() }} repeated {{ found.gone === 1 ? 'row' : 'rows' }} found.</p>
      <button v-if="preview || found" type="button" class="btn primary" :disabled="busy || working" @click="apply">
        <AppIcon name="check" :size="16" />{{ preview ? 'Split' : 'Remove' }}
      </button>
      <p v-if="done" role="status">{{ done }}</p>
      <p v-if="error" role="alert">{{ error }}</p>
    </form>
  </SidePanel>
</template>
<style scoped>
fieldset {
  min-width: 0;
  border: 0;
  padding: 0;
}
legend {
  margin-bottom: 8px;
}
table {
  display: block;
  overflow-x: auto;
  border-collapse: collapse;
  font-size: 13px;
}
td {
  border: 1px solid var(--line);
  padding: 4px 8px;
}
</style>
