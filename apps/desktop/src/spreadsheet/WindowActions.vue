<script setup lang="ts">
import Reshape from './Reshape.vue';
import { computed, ref, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { GridRange } from '@/components/grid/grid';
import type { DataTable } from '@/bindings/DataTable';
import { AppError, call } from '@/lib/bridge';
import { invokeDataCommand, defaultImportOptions, type TransformStep } from '@/lib/data';
import ModalDialog from '@/components/ModalDialog.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { printRows } from './find/selection';
import { readFailure } from './read';
import { tables } from './open';
import type { windowEditor } from './windowEditor';
const props = defineProps<{
  panel: string;
  file: OpenedFile;
  sheet: string;
  range: GridRange;
  address: string;
  headings: string[];
  width: number;
  rows: number;
  total: number;
  heading: number;
  locked: boolean;
  editor: ReturnType<typeof windowEditor>;
  ask: <T>(name: string, params?: Record<string, unknown>, grant?: string, others?: string[]) => Promise<T | undefined>;
}>();
const emit = defineEmits<{ close: []; compare: [left?: DataTable, right?: { file: OpenedFile; table: DataTable }] }>();
const busy = ref(false),
  error = ref(''),
  status = ref('');
const column = ref(1),
  action = ref('spaces'),
  preview = ref<{ count: number; examples: { row: number; value: string }[] }>(),
  saved = ref<TransformStep[]>([]);
const all = ref(false),
  format = ref('xlsx'),
  repeatHeading = ref(false),
  pageRows = ref(0);
const height = computed(() => props.range.lastRow - props.range.firstRow + 1);
const width = computed(() => props.range.lastColumn - props.range.firstColumn + 1);
const selected = computed(() => Math.max(0, props.range.lastRow - Math.max(props.range.firstRow - 1, props.heading)));
watch(
  () => props.panel,
  () => {
    error.value = status.value = '';
    preview.value = undefined;
    column.value = props.range.firstColumn;
    all.value = props.panel === 'Save a copy' || !selected.value;
  },
  { immediate: true },
);
watch([column, action], () => {
  preview.value = undefined;
  status.value = '';
});
async function perform(fn: () => Promise<void>) {
  if (busy.value || props.locked) return;
  busy.value = true;
  error.value = status.value = '';
  try {
    await fn();
  } catch (e) {
    error.value = e instanceof Error && !(e instanceof AppError) ? e.message : readFailure(e);
  } finally {
    busy.value = false;
  }
}
const sequence = (start: number, n: number) => Array.from({ length: n }, (_, i) => start + i);
async function read(r: number, c: number, h: number, w: number) {
  if (h * w > 50000 || w > 256 || !w || !h) throw Error('Choose a smaller selection with up to 50,000 cells and 256 columns.');
  const rows: { source: number; values: string[] }[] = [];
  const size = Math.max(1, Math.min(256, Math.floor(8192 / w)));
  let bytes = 0;
  for (let i = 0; i < h; i += size) {
    const block = await props.ask<{ data: typeof rows }>('window', {
      copy: true,
      rows: sequence(r + i, Math.min(h - i, size)),
      columns: sequence(c, w),
    });
    if (!block || block.data.length !== Math.min(h - i, size)) throw Error('Select the cells again.');
    for (const row of block.data) {
      for (const text of row.values) bytes += text.length;
      if (bytes > 4_000_000) throw Error('Choose a smaller selection.');
      rows.push(row);
    }
  }
  return rows;
}
function print() {
  void perform(async () => {
    const area = { ...props.range },
      title = props.file.name + ' · ' + props.sheet,
      h = height.value,
      w = width.value;
    const rows = await read(area.firstRow, area.firstColumn, h, w);
    const headings = repeatHeading.value ? props.headings.slice(area.firstColumn - 1, area.lastColumn) : undefined;
    const limit = Number(pageRows.value);
    if (!Number.isInteger(limit) || limit < 0 || limit > 10000)
      throw Error('Choose a whole number of rows between 0 and 10,000.');
    await printRows(title, h, w, (r, c) => rows[r]!.values[c]!, headings, limit);
    emit('close');
  });
}
function exportCopy() {
  void perform(async () => {
    const dest = await call('pickSave', { name: props.file.name.replace(/\.[^.]+$/, '') + '-copy.' + format.value });
    if (!dest) return;
    const rows = all.value ? props.total : props.rows;
    if (await props.ask('export', { scope: all.value ? 'all' : 'visible', format: format.value }, dest.grant))
      status.value = 'Saved ' + rows.toLocaleString() + (rows === 1 ? ' row.' : ' rows.');
  });
}
function compare() {
  void perform(async () => {
    if (all.value && props.rows === props.total && !props.editor.state.value?.changes) {
      emit('compare');
      return;
    }
    const area = props.range;
    const r = all.value ? props.heading + 1 : Math.max(props.heading + 1, area.firstRow);
    const c = all.value ? 1 : area.firstColumn;
    const h = all.value ? props.rows : selected.value,
      w = all.value ? props.width : width.value;
    const data = await read(r, c, h, w);
    const headers = props.headings.slice(c - 1, c + w - 1);
    const table: DataTable = {
      headers,
      columns: [],
      rows: data.map((row) => ({ sourceRow: row.source, cells: row.values })),
      sheetName: props.sheet,
      availableSheets: [],
      sourceKind: /\.csv$/i.test(props.file.name) ? 'csv' : 'xlsx',
      sourceName: props.file.name,
      warnings: [],
      delimiter: null,
      dateConvention: 'ymd',
      encoding: 'utf-8',
    };
    emit('compare', table);
  });
}
function inspect() {
  void perform(async () => {
    const result = await props.ask<NonNullable<typeof preview.value>>('change', {
      operation: 'previewClean',
      action: action.value,
      column: column.value,
    });
    if (!result?.count) status.value = 'No rows would change.';
    else preview.value = result;
  });
}
function apply() {
  const col = column.value,
    mode = action.value;
  void perform(async () => {
    const ok = await props.editor.run(() => props.editor.update('change', { operation: 'clean', action: mode, column: col }));
    if (!ok) return;
    status.value = 'Applied the changes. Use Undo to restore the previous values.';
    if (mode === 'spaces')
      saved.value.push({
        op: 'find-replace',
        regex: true,
        column: props.headings[col - 1]!,
        find: '^ +| +$|( ) +',
        replace: '$1',
        caseSensitive: true,
      });
    preview.value = undefined;
  });
}
function saveSteps() {
  void perform(async () => {
    const dest = await call('pickSave', { name: props.file.name.replace(/\.[^.]+$/, '') + '-steps.json' });
    if (!dest) return;
    await invokeDataCommand('dataSaveProfile', {
      origins: [props.file.handle],
      grant: dest.grant,
      profile: { version: 1, steps: saved.value },
    });
    status.value = 'Steps saved.';
  });
}
function repeat() {
  void perform(async () => {
    const [file] = await call('pickFiles', { many: false, kinds: ['document'], only: tables });
    if (!file?.handle) return;
    // Compare owns the two imported copies. Never re-read the displayed grid
    // or infer a saved profile from the visible row order.
    async function side(file: OpenedFile) {
      const table = await invokeDataCommand<DataTable>('dataLoad', { handle: file.handle, options: defaultImportOptions() });
      return invokeDataCommand<DataTable>('dataTransform', { table, steps: saved.value });
    }
    emit('compare', await side(props.file), { file, table: await side(file) });
  });
}
</script>
<template>
  <ModalDialog v-if="panel === 'Print'" title="Print selection" @close="emit('close')">
    <form class="stack" @submit.prevent="print">
      <strong>{{ sheet }} · {{ address }}</strong>
      <p>
        {{ height.toLocaleString() }} visible {{ height === 1 ? 'row' : 'rows' }} · {{ width.toLocaleString() }}
        {{ width === 1 ? 'column' : 'columns' }}.
      </p>
      <label><input v-model="repeatHeading" type="checkbox" /> Repeat heading on every page</label>
      <label>Rows per page (0 for automatic)<input class="input" type="number" v-model="pageRows" min="0" max="10000" /></label>
      <p v-if="error" role="alert">{{ error }}</p>
      <div class="row">
        <button class="btn" type="button" @click="emit('close')">Cancel</button>
        <button class="btn primary" type="submit" autofocus :disabled="busy">Print</button>
      </div>
    </form>
  </ModalDialog>
  <SidePanel v-else-if="['Compare', 'Save a copy', 'Clean'].includes(panel)" :title="panel" @close="emit('close')">
    <div class="stack">
      <form v-if="panel === 'Save a copy'" class="stack" @submit.prevent="exportCopy">
        <label
          >Format<select v-model="format" class="input">
            <option value="xlsx">Excel (.xlsx)</option>
            <option value="csv">CSV (.csv)</option>
          </select></label
        >
        <label><input type="radio" v-model="all" :value="true" /> All rows ({{ total.toLocaleString() }})</label>
        <label><input type="radio" v-model="all" :value="false" /> Visible rows ({{ rows.toLocaleString() }})</label>
        <p class="hint">Only displayed values are included in this copy.</p>
        <button class="btn primary" :disabled="busy || locked" type="submit">Save a copy</button>
      </form>
      <form v-else-if="panel === 'Compare'" class="stack" @submit.prevent="compare">
        <label><input type="radio" v-model="all" :value="false" :disabled="!selected" /> Selected cells · {{ address }}</label>
        <label><input type="radio" v-model="all" :value="true" /> All visible cells</label>
        <p>
          {{ all ? rows : selected }} {{ (all ? rows : selected) === 1 ? 'row' : 'rows' }} ·
          {{ all ? props.width : width }} columns
        </p>
        <p class="hint">Heading row {{ heading }} supplies the column names.</p>
        <button class="btn primary" :disabled="busy || locked">Use these cells</button>
      </form>
      <form v-else class="stack" @submit.prevent="inspect">
        <p class="hint">Only visible rows below the heading will change. Formula cells stay intact.</p>
        <label
          >Action<select class="input" aria-label="Action" v-model="action">
            <option value="spaces">Remove extra spaces</option>
            <option value="trim">Trim spaces</option>
            <option value="upper">Uppercase</option>
            <option value="lower">Lowercase</option>
          </select></label
        >
        <label
          >Column<select
            class="input"
            aria-label="Column"
            :value="headings[column - 1]"
            @change="column = Number(($event.target as HTMLSelectElement).selectedIndex) + 1"
          >
            <option v-for="(label, i) in headings" :key="i" :value="label">{{ label }}</option>
          </select></label
        >
        <button class="btn" :disabled="busy || locked">Preview changes</button>
        <template v-if="preview">
          <p v-for="e in preview.examples" :key="e.row" class="clip">Row {{ e.row }} · {{ e.value }}</p>
          <button class="btn primary" type="button" :disabled="busy || locked" @click="apply">
            Apply {{ preview.count }} {{ preview.count === 1 ? 'change' : 'changes' }}
          </button>
        </template>
        <template v-if="saved.length"
          ><button class="btn" type="button" @click="saveSteps">Save steps</button>
          <button class="btn" type="button" @click="repeat">Use on another file</button></template
        >
      </form>
      <Reshape v-if="panel === 'Clean'" :file="file" :headings="headings" :ask="ask" :locked="locked || busy" />
      <p v-if="status" role="status">{{ status }}</p>
      <p v-if="error" role="alert">{{ error }}</p>
    </div>
  </SidePanel>
</template>
