<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { columnName } from '@/components/grid/grid';
import SidePanel from '@/components/work/SidePanel.vue';
import type { Edit } from './edit';
import { keepReading, keptReading, numberForms, readingPreview, reason, type ColumnReading, type FileReading } from './read';
import type { SheetView } from './view';
import { defaultImportOptions, type DataImportOptions } from '@/lib/data';
const props = defineProps<{ view: SheetView; notices: string[]; applyImport?: (edits: Edit[]) => void | Promise<void> }>();
const emit = defineEmits<{ read: [options: DataImportOptions]; applied: [] }>();
const sheet = props.view.sheet;
const delimited = !!sheet.delimiter && !!props.view.file;
const heading = ref(props.view.heading);
const delimiter = ref(sheet.delimiter);
const encoding = ref(sheet.encoding.toLowerCase());
const dates = ref(sheet.dateConvention);
const reread = computed(
  () =>
    delimiter.value !== sheet.delimiter ||
    encoding.value !== sheet.encoding.toLowerCase() ||
    dates.value !== sheet.dateConvention ||
    heading.value !== sheet.heading,
);
const file = ref<FileReading>('keep');
const column = ref(props.view.columns[props.view.selection.firstColumn - 1] ?? 1);
const columns = ref<Record<number, ColumnReading>>({});
// The recorded exceptions of this file come back after a fresh read, so a person
// sees the same choices. They stay only where each column kept its heading.
const heads = () => props.view.columns.map((c) => props.view.text(props.view.heading, c));
if (delimited) {
  const kept = keptReading(props.view.file?.handle, heads());
  if (kept) {
    file.value = kept.file;
    columns.value = kept.columns;
    // The panel shows the column the person was reading, also after a fresh read.
    if (props.view.columns.includes(kept.at)) column.value = kept.at;
  }
}
onBeforeUnmount(() => {
  if (delimited && !props.view.table) keepReading(props.view.file?.handle, heads(), file.value, columns.value, column.value);
});
const choice = computed<ColumnReading | 'file'>({
  get: () => columns.value[column.value] ?? 'file',
  set: (value) => {
    if (value === 'file') delete columns.value[column.value];
    else columns.value[column.value] = value;
  },
});
const preview = computed(() =>
  delimited && !props.view.table && !reread.value && (file.value !== 'keep' || Object.keys(columns.value).length)
    ? readingPreview(sheet, file.value, columns.value)
    : undefined,
);
const sample = computed(() => {
  const start = sheet.rows.findIndex((r) => r.row > sheet.heading);
  if (start < 0) return [];
  return sheet.rows.slice(start, start + 3).map(({ row }) => {
    const cell = props.view.cell(row, column.value);
    const after = preview.value?.changes.find(({ edit }) => edit.row === row && edit.column === column.value)?.edit;
    return { row, value: after?.value ?? cell?.raw ?? '', kind: after?.kind ?? cell?.kind };
  });
});
const page = ref(0),
  pageSize = 20;
const busy = ref(false),
  error = ref('');
watch([preview, heading, delimiter, encoding, dates], () => {
  page.value = 0;
  error.value = '';
});
async function apply() {
  const view = props.view;
  if (view.table || busy.value || view.sheet !== sheet || view.protectedEdits?.()) return;
  if (delimited && reread.value) {
    if (!sheet.rows.some((row) => row.row === heading.value)) {
      error.value = 'Choose the start of a row in this file.';
      return;
    }
    emit('read', {
      ...defaultImportOptions(),
      delimiter: delimiter.value,
      encoding: encoding.value,
      dateConvention: dates.value,
      headerRow: heading.value - 1,
    });
    return;
  }
  const result = preview.value;
  if (result?.changes.length) {
    if (result.overflow || !props.applyImport) return;
    busy.value = true;
    error.value = '';
    try {
      await props.applyImport(result.changes.map((change) => change.edit));
    } catch (e) {
      error.value = reason(e);
      return;
    } finally {
      busy.value = false;
    }
    if (props.view !== view) return;
    emit('applied');
  }
  view.heading = heading.value;
  view.confirmed = true;
  view.panel = null;
}
</script>
<template>
  <SidePanel title="How was this read?" @close="!busy && (view.panel = null)">
    <form class="stack" :aria-busy="busy" @submit.prevent="apply">
      <fieldset class="stack" :disabled="busy">
        <p v-for="line in notices" :key="line" class="hint">{{ line }}</p>
        <p v-if="view.table" class="hint">
          Heading row {{ view.heading }} is fixed for this table.
          <span v-if="view.file && view.sheet.rows.length">Undo the cleaning steps to change how the file is read.</span>
        </p>
        <label v-else class="stack"
          >Heading row<input
            aria-label="Heading row"
            class="input"
            type="number"
            v-model.number="heading"
            required
            min="1"
            :max="view.allRows.at(-1)"
        /></label>
        <template v-if="delimited && !view.table">
          <label class="stack"
            >Separator
            <select v-model="delimiter" class="select" aria-label="Separator">
              <option value=",">Comma</option>
              <option value=";">Semicolon</option>
              <option :value="'\t'">Tab</option>
              <option value="|">Vertical bar</option>
            </select>
          </label>
          <label class="stack"
            >Encoding
            <select v-model="encoding" class="select" aria-label="Encoding">
              <option value="utf-8">UTF-8</option>
              <option value="utf-8-bom">UTF-8 with a byte order mark</option>
              <option value="utf-16le">UTF-16 LE</option>
              <option value="utf-16be">UTF-16 BE</option>
              <option value="windows-1252">Windows-1252</option>
              <option value="iso-8859-1">ISO-8859-1</option>
            </select>
          </label>
          <label class="stack"
            >Date order
            <select v-model="dates" class="select" aria-label="Date order">
              <option value="auto">Automatic</option>
              <option value="ymd">Year, month, day</option>
              <option value="mdy">Month, day, year</option>
              <option value="dmy">Day, month, year</option>
            </select>
          </label>
          <p v-if="reread" class="hint">
            Read again before choosing how to read each column. Choices stay with the columns that keep their heading.
          </p>
          <template v-else-if="view.columns.length">
            <label class="stack"
              >Numbers in this file
              <select v-model="file" class="select" aria-label="Numbers in this file">
                <option value="keep">As read</option>
                <option v-for="(form, key) in numberForms" :key="key" :value="key">{{ form.label }}</option>
              </select>
            </label>
            <label class="stack"
              >Column
              <select v-model="column" class="select" aria-label="Column">
                <option v-for="c in view.columns" :key="c" :value="c">
                  {{ columnName(c) }} · {{ view.text(heading, c).slice(0, 60) }}{{ columns[c] ? ' · Custom' : '' }}
                </option>
              </select>
            </label>
            <label class="stack"
              >Read column as
              <select v-model="choice" class="select" aria-label="Read column as">
                <option value="file">Use file setting</option>
                <option value="keep">As read</option>
                <option value="text">Text</option>
                <option v-for="(form, key) in numberForms" :key="key" :value="key">Number · {{ form.label }}</option>
                <option value="ymd">Date · 2026-03-15</option>
                <option value="dmy">Date · 15/03/2026</option>
                <option value="mdy">Date · 03/15/2026</option>
              </select>
            </label>
            <ul v-if="sample.length" aria-label="Column preview">
              <li v-for="item in sample" :key="item.row">
                {{ columnName(column) }}{{ item.row }} · {{ item.value.slice(0, 80) }}{{ item.value.length > 80 ? '…' : '' }} ({{
                  item.kind ?? 'empty'
                }})
              </li>
            </ul>
            <p class="hint">
              Codes with leading zeros, long numbers and currency symbols stay as text. The file setting skips ID, code and
              version columns.
            </p>
            <template v-if="preview">
              <p v-if="preview.overflow" role="alert">More than 10,000 changes. Choose fewer columns or split the file.</p>
              <template v-else>
                <p role="status">
                  {{ preview.changes.length }} changed {{ preview.changes.length === 1 ? 'value' : 'values' }} across all rows,
                  including filtered rows.
                </p>
                <ol v-if="preview.changes.length" aria-label="Changed values" class="stack">
                  <li
                    v-for="{ before, kind, edit } in preview.changes.slice(page, page + pageSize)"
                    :key="edit.row + ':' + edit.column"
                  >
                    <strong>{{ columnName(edit.column) }}{{ edit.row }}</strong> · {{ before }} ({{ kind }}) →
                    {{ edit.value }} ({{ edit.kind }})
                  </li>
                </ol>
                <div v-if="preview.changes.length > pageSize" class="row wrap">
                  <button type="button" class="btn" :disabled="!page" @click="page -= pageSize">Previous</button>
                  <span>{{ page + 1 }}–{{ Math.min(page + pageSize, preview.changes.length) }}</span>
                  <button
                    type="button"
                    class="btn"
                    :disabled="page + pageSize >= preview.changes.length"
                    @click="page += pageSize"
                  >
                    Next
                  </button>
                </div>
                <p v-if="preview.kept" class="hint">{{ preview.kept }} did not match. Original text kept. Examples:</p>
                <p v-for="item in preview.examples" :key="item.row + ':' + item.column" class="hint">
                  {{ columnName(item.column) }}{{ item.row }} · {{ item.raw.slice(0, 80) }}{{ item.raw.length > 80 ? '…' : '' }}
                </p>
                <p v-if="preview.changes.length" class="hint">Apply as one edit. Save a copy to keep it.</p>
              </template>
            </template>
          </template>
        </template>
        <template v-else>
          <p>Separator · {{ sheet.delimiter === '\t' ? 'Tab' : (sheet.delimiter ?? 'Workbook cells') }}</p>
          <p>Encoding · {{ sheet.encoding }}</p>
          <p>
            Date order ·
            {{ ['1900', '1904'].includes(sheet.dateConvention) ? 'Excel ' + sheet.dateConvention : sheet.dateConvention }}
          </p>
        </template>
        <p v-if="error" role="alert">{{ error }}</p>
        <button
          v-if="!view.table"
          type="submit"
          class="btn"
          :disabled="preview?.overflow || (!!preview?.changes.length && !applyImport)"
        >
          {{ busy ? 'Checking…' : preview?.changes.length ? 'Apply changes' : delimited ? 'Read again' : 'Use heading row' }}
        </button>
      </fieldset>
    </form>
  </SidePanel>
</template>
<style scoped>
fieldset,
ul,
ol {
  min-width: 0;
  padding: 0;
  margin: 0;
  border: 0;
  list-style: none;
}
select {
  max-width: 100%;
}
li {
  white-space: pre-wrap;
}
</style>
