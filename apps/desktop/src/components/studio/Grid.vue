<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { activeId, closing, locked, openReviewedTable } from '@/lib/store';
import { rememberOrigin } from '@/lib/sendTo/route';
import { openAsNewSheet } from '@/spreadsheet/starting';
import { tableToDataStudio } from '@/lib/devtools/transfers';
import { sampleAddress, sampleTable } from '@/lib/devtools/sampleData';
import { csv, type Table } from '@/lib/studio/transform';
import { sheetMarkers, sheetValue } from '@/lib/studio/sheet';
import type { Options } from '@/lib/studio/document';
import { plural } from '@/lib/format';
import AppIcon from '../AppIcon.vue';
const props = defineProps<{ data: Table; options: Options }>();
const hidden = ref(new Set<number>()),
  query = ref(''),
  sort = ref(-1),
  descending = ref(false),
  page = ref(0);
const sample = ref(false);
const data = computed(() => (sample.value ? sampleTable(props.data) : props.data));
const mailboxes = ref<{ name: string; id: string }[]>([]);
const project = ref('');
const sending = ref(false);
const message = ref('');
const columns = computed(() => data.value.columns.map((_, i) => i).filter((i) => !hidden.value.has(i)));
const rows = computed(() => {
  const values = data.value.rows,
    term = query.value.toLowerCase();
  const list = values.flatMap((row, index) => (!term || row.some((c) => c.toLowerCase().includes(term)) ? [index] : []));
  const i = sort.value;
  if (i >= 0) {
    const compare = new Intl.Collator(undefined, { numeric: true }).compare;
    list.sort((a, b) => compare(values[a]![i]!, values[b]![i]!) * (descending.value ? -1 : 1));
  }
  return list;
});
const readOnly = computed(
  () => rows.value.length >= 1000 || columns.value.length > 52 || (rows.value.length + 1) * columns.value.length > 10000,
);
const textColumns = ref(new Set<number>());
const types = computed(() => {
  const labels = data.value.columns.map(() => new Set<string>());
  for (const row of rows.value)
    data.value.kinds?.[row]?.forEach((kind, col) => {
      if (kind !== 'missing' && kind !== 'null') labels[col]!.add(kind);
    });
  return labels.map((kinds) => (kinds.size > 1 ? 'mixed' : ([...kinds][0] ?? 'text')));
});
function marker(row: number, col: number) {
  const kind = data.value.kinds?.[row]?.[col];
  if (kind === 'missing') return 'Missing';
  if (kind === 'null') return 'null';
  if (kind === 'string') {
    const value = data.value.rows[row]![col]!;
    if (!value) return 'Empty string';
    const shown = sheetValue(kind, value, false);
    if (shown !== value) return shown;
  }
}
let revision = 0;
watch([data, query, sort, descending, () => [...hidden.value], () => [...textColumns.value], activeId], () => revision++, {
  flush: 'sync',
});
onBeforeUnmount(() => revision++);
const size = computed(() => Math.max(1, Math.min(100, Math.floor(2000 / columns.value.length))));
watch([query, columns], () => (page.value = 0));
watch(
  () => props.data,
  () => {
    sample.value = false;
  },
);
watch(data, () => {
  textColumns.value.clear();
  hidden.value.clear();
  sort.value = -1;
  page.value = 0;
  query.value = '';
  mailboxes.value = [];
  project.value = '';
  message.value = '';
});
function visibleTable(): Table {
  return {
    columns: columns.value.map((i) => data.value.columns[i]!),
    rows: rows.value.map((row) => columns.value.map((i) => data.value.rows[row]![i]!)),
  };
}
async function openSheet(event: MouseEvent) {
  if (sending.value || !rows.value.length || locked.value || closing.value) return;
  const from = { id: activeId.value, focus: event.currentTarget as HTMLElement },
    here = revision;
  const table = visibleTable();
  const kinds = rows.value.map((row, n) => {
    const emptyRow = columns.value.every((i) => data.value.kinds?.[row]?.[i] === 'missing');
    return columns.value.map((i, j) => {
      const kind = data.value.kinds?.[row]?.[i];
      if (kind) table.rows[n]![j] = sheetValue(kind, table.rows[n]![j]!, emptyRow);
      return textColumns.value.has(i) ? 'string' : (kind ?? 'string');
    });
  });
  const sheet = tableToDataStudio(table, sample.value);
  sending.value = true;
  message.value = '';
  try {
    if (readOnly.value) openReviewedTable(sheet, undefined, true);
    else if (!(await openAsNewSheet(sheet, () => here === revision && !locked.value && !closing.value, kinds))) return;
    rememberOrigin(from);
  } catch (e) {
    if (here === revision) message.value = e instanceof Error ? e.message : explain(asError(e)).title;
  } finally {
    sending.value = false;
  }
}
function exportCsv() {
  return csv(visibleTable(), props.options);
}
async function chooseMailbox() {
  const current = data.value;
  message.value = '';
  sending.value = true;
  try {
    const { projects } = await call('mailWorkspace');
    if (current !== data.value) return;
    mailboxes.value = projects.filter((p) => p.status.smtpRunning).map(({ project }) => ({ id: project.id, name: project.name }));
    project.value = mailboxes.value[0]?.id ?? '';
    if (!project.value) message.value = 'Start SMTP in Email Sandbox, then try again.';
  } catch (error) {
    if (current === data.value) message.value = explain(asError(error)).title;
  } finally {
    sending.value = false;
  }
}
// Only a made-up address can reach the existing local sample command.
const address = computed(() => (sample.value && rows.value.length ? sampleAddress(rows.value[0]!) : ''));
async function sendSample() {
  if (!project.value || !address.value || sending.value) return;
  const current = data.value;
  sending.value = true;
  try {
    const result = await call('mailSendSample', { project: project.value, to: address.value });
    if (current === data.value) message.value = result.message;
  } catch (error) {
    if (current === data.value) message.value = explain(asError(error)).title;
  } finally {
    sending.value = false;
  }
}
defineExpose({ exportCsv });
</script>
<template>
  <div class="bar">
    <input v-model="query" class="wide" type="search" placeholder="Filter rows" aria-label="Filter rows" />
    <select
      aria-label="Show or hide column"
      @change="
        (e) => {
          const s = e.target as HTMLSelectElement;
          const i = s.selectedIndex - 1;
          if (!hidden.delete(i) && columns.length > 1) hidden.add(i);
          s.selectedIndex = 0;
        }
      "
    >
      <option selected disabled>Columns</option>
      <option v-for="(key, i) in data.columns" :key="i">{{ hidden.has(i) ? '' : '✓ ' }}{{ key }}</option>
    </select>
    <span class="count">{{ plural(rows.length, 'row') }}</span><button :disabled="!page" @click="page--">Previous</button
    ><button :disabled="(page + 1) * size >= rows.length" @click="page++">Next</button>
  </div>
  <div class="bar handoff">
    <button type="button" :disabled="sending || !rows.length" @click="openSheet">Open in Spreadsheet Studio</button>
    <button type="button" :disabled="sending" @click="sample = !sample">
      {{ sample ? 'Show original data' : 'Create sample data' }}
    </button>
    <button v-if="sample && !mailboxes.length" type="button" :disabled="sending" @click="chooseMailbox">Email Sandbox</button>
  </div>
  <p v-if="readOnly" class="hint">
    Opens for review only. For editing, filter to 999 rows, 52 columns and 10,000 cells including headings.
  </p>
  <details v-else-if="!sample" class="types">
    <summary>Sheet types{{ textColumns.size ? ` · ${textColumns.size} as text` : '' }}</summary>
    <p>Long numbers stay as text. {{ sheetMarkers }}</p>
    <label v-for="i in columns" :key="i">
      <input v-model="textColumns" type="checkbox" :value="i" />Keep {{ data.columns[i] }} as text
      <small>{{ types[i] }} → {{ textColumns.has(i) ? 'text' : 'original types' }}</small>
    </label>
  </details>
  <div v-if="sample && mailboxes.length" class="bar handoff">
    <select v-model="project" :disabled="sending" aria-label="Email Sandbox project">
      <option v-for="box in mailboxes" :key="box.id" :value="box.id">{{ box.name }}</option>
    </select>
    <span v-if="address">{{ address }}</span>
    <button type="button" :disabled="!address || !project || sending" @click="sendSample">Send sample email</button>
  </div>
  <p v-if="message" role="status" class="hint">{{ message }}</p>
  <div class="sheet selectable" tabindex="0" role="region" aria-label="JSON table">
    <table>
      <thead>
        <tr>
          <th class="n" scope="col" aria-label="Row" />
          <th
            v-for="i in columns"
            :key="i"
            scope="col"
            :aria-sort="sort === i ? (descending ? 'descending' : 'ascending') : undefined"
          >
            <button
              @click="
                descending = sort === i && !descending;
                sort = i;
              "
            >
              {{ data.columns[i] }}<AppIcon v-if="sort === i" :name="descending ? 'down' : 'up'" :size="13" />
            </button>
            <small v-if="data.kinds">{{ types[i] }}</small>
          </th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="(row, n) in rows.slice(page * size, (page + 1) * size)" :key="n">
          <th class="n" scope="row">{{ page * size + n + 1 }}</th>
          <td v-for="i in columns" :key="i">
            <em v-if="marker(row, i)">{{ marker(row, i) }}</em><template v-else>{{ data.rows[row]![i] }}</template>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
<style scoped>
.types {
  padding: 4px 10px;
  max-height: 9rem;
  overflow: auto;
  overflow-wrap: anywhere;
}
.types label {
  display: flex;
  gap: 6px;
  align-items: center;
}
small,
em {
  color: var(--muted);
  font-weight: 400;
}
.handoff {
  flex-wrap: wrap;
  gap: 4px;
}
.handoff select {
  max-width: 100%;
}
.wide {
  flex: 1 1 130px;
}
.count {
  color: var(--muted);
  padding-inline: 6px;
  font-variant-numeric: tabular-nums;
}
.sheet {
  overflow: auto;
  flex: 1;
  min-height: 150px;
  border-top: 1px solid var(--line);
}
table {
  border-collapse: separate;
  border-spacing: 0;
  width: 100%;
  text-align: left;
  font-variant-numeric: tabular-nums;
}
thead th {
  position: sticky;
  top: 0;
  z-index: 1;
  padding: 3px 1px;
  background: color-mix(in srgb, var(--sunken) 70%, var(--panel));
}
thead button {
  font-weight: 600;
}
td,
th {
  border-bottom: 1px solid var(--line);
  padding: 7px 11px;
  white-space: pre;
  max-width: 34em;
  overflow: auto;
}
.n {
  width: 1%;
  padding-inline: 12px 8px;
  text-align: right;
  font-weight: 400;
  color: var(--faint);
  user-select: none;
}
tbody tr:hover {
  background: color-mix(in srgb, var(--tint) 55%, transparent);
}
</style>
