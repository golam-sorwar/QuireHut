<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { OcrPage } from '@/bindings/OcrPage';
import type { OpenedFile } from '@/bindings/OpenedFile';
import SendTo from '@/components/work/SendTo.vue';
import { textOf } from '@/lib/capture';
import { tableFromPdf } from '@/lib/data';
import { reviewTable } from '@/lib/review';
import { activeId, sourceProblem } from '@/lib/store';
import { asWritten } from '@/spreadsheet/starting';
import { incomingLines } from '@/words/clean';

const props = defineProps<{ id: string; file: OpenedFile; page: OcrPage; pending: boolean; uncertain: number }>();
const mode = ref<'text' | 'table'>('text'),
  numeric = ref<number[]>([]),
  approved = ref(false);
const text = computed(() => textOf(props.page));
const rows = computed(() => (mode.value === 'table' ? reviewTable(props.page) : undefined));
const kinds = computed(() => {
  const cells = rows.value;
  if (!cells) return [];
  const columns = cells[0]!.map((_, c) => (numeric.value.includes(c) ? 'number' : 'text'));
  const data = cells.slice(1);
  const read = asWritten(
    cells,
    data.map(() => columns),
  );
  return data.map((row, r) => row.map((value, c) => (read(value, c, r + 1).kind === 'number' ? 'number' : 'text')));
});
const problem = computed(() => {
  if (props.pending) return 'Confirm the change to this word first.';
  if (props.uncertain) return 'Confirm each uncertain word before sending.';
  if (mode.value === 'table' && !rows.value)
    return 'Use text instead. A table needs a heading and data lines with the same number of cells. It can hold up to 100 rows, 16 columns and 1,000 short cells.';
  if (mode.value === 'text' && incomingLines(text.value, 'selection').join('\n') !== text.value)
    return 'This page can’t be copied as plain text without losing content.';
  return sourceProblem(props.file);
});
watch([() => props.page, mode, numeric, problem, () => props.file.revision], () => {
  approved.value = false;
});
function checkCopy() {
  if (!approved.value || problem.value || activeId.value !== props.id) throw Error();
}
function passage() {
  checkCopy();
  return text.value;
}
function table() {
  checkCopy();
  if (!rows.value) throw Error();
  return rows.value;
}
function sheet() {
  const cells = table(),
    headers = cells[0]!;
  const source = tableFromPdf(
    {
      name: `Page ${props.page.page + 1}`,
      parts: [props.page],
      columns: headers.length,
      cells: cells.slice(1).flatMap((values, row) => values.map((text, column) => ({ row, column, text, doubt: '' }))),
    },
    props.file.name,
  );
  return {
    ...source,
    sourceKind: 'ocr-table' as const,
    headers,
    columns: source.columns.map((column, i) => ({ ...column, name: headers[i]! })),
    kinds: kinds.value,
  };
}
</script>
<template>
  <section v-if="text" class="stack copy" aria-label="Review and send this page">
    <label class="field">
      <span class="label">Copy this page as</span>
      <select v-model="mode" class="select" aria-label="Copy this page as">
        <option value="text">Text</option>
        <option value="table">Table</option>
      </select>
    </label>
    <p v-if="mode === 'text'" class="preview scroll" dir="auto" tabindex="0">{{ text }}</p>
    <template v-else-if="rows">
      <p class="hint">
        One word per cell. The first line gives the headings. In a spreadsheet, cells stay text unless you choose numbers.
      </p>
      <div class="preview scroll" tabindex="0" role="region" aria-label="Table preview">
        <table>
          <thead>
            <tr>
              <th v-for="(name, c) in rows[0]" :key="c" scope="col">
                <bdi>{{ name }}</bdi>
                <label
                  ><input type="checkbox" v-model="numeric" :value="c" :aria-label="`Use numbers in column ${c + 1}`" />
                  Numbers</label
                >
              </th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(row, r) in rows.slice(1)" :key="r">
              <td v-for="(cell, c) in row" :key="c">
                <bdi>{{ cell }}</bdi><small v-if="numeric.includes(c) && cell">{{
                  kinds[r]![c] === 'number' ? 'Number' : 'Text'
                }}</small>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>
    <p v-if="problem" class="hint" role="status">{{ problem }}</p>
    <label v-else
      ><input type="checkbox" v-model="approved" aria-label="I checked this copy against the scan" /> I checked this copy against
      the scan</label
    >
    <SendTo
      v-if="approved && !problem"
      :title="`${file.name}, page ${page.page + 1}`"
      :page="page.page + 1"
      :literal-text="mode === 'text' ? passage : undefined"
      :rows="rows ? table : undefined"
      :records="rows ? sheet : undefined"
    />
  </section>
</template>
<style scoped>
.copy {
  min-width: 0;
  gap: var(--gap-2);
}
.preview {
  max-height: 14rem;
  min-width: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  padding: var(--gap-2);
}
table {
  width: 100%;
  border-collapse: collapse;
}
th,
td {
  min-width: 6rem;
  padding: var(--gap-1);
  text-align: start;
  border: 1px solid var(--line);
}
th label,
small {
  display: block;
  font-weight: 400;
  color: var(--muted);
}
</style>
