<script setup lang="ts">
import SendTo from '@/components/work/SendTo.vue';
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { copyText } from '@/lib/clipboard';
import { gridText } from '@/components/grid/grid';
import { call } from '@/lib/bridge';
import { activeId, openReviewedTable } from '@/lib/store';
import { rememberOrigin } from '@/lib/sendTo/route';
import type { DataTable } from '@/lib/data';
import { readFailure } from './read';
import {
  MOST_VALUES,
  SUMMARY_DEFAULT_WIDTH,
  SUMMARY_MIN_WIDTH,
  calcs,
  clampSummaryWidth,
  percent,
  plainChart,
  suggest,
  together,
  type Aggregate,
  type Calc,
  type Config,
  type Detail,
} from './summary';
import SummaryChart from './SummaryChart.vue';

const WIDTH_KEY = 'quirehut.summaryPanelWidth';
function readStoredWidth() {
  try {
    const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(WIDTH_KEY) : null;
    const parsed = raw ? Number(raw) : NaN;
    return Number.isFinite(parsed) && parsed > 0 ? parsed : SUMMARY_DEFAULT_WIDTH;
  } catch {
    return SUMMARY_DEFAULT_WIDTH;
  }
}
function storeWidth(width: number) {
  try {
    if (typeof localStorage !== 'undefined') localStorage.setItem(WIDTH_KEY, String(width));
  } catch {
    /* Ignore storage errors in restricted contexts. */
  }
}

const props = defineProps<{
  title: 'Summary' | 'Chart';
  headings: string[];
  run: (config: Config) => Promise<Aggregate | undefined>;
  initial?: Config;
  scope?: object;
  compute?: import('./summary').Compute;
  handle?: string;
  name?: string;
}>();
const emit = defineEmits<{ close: []; detail: [value: Detail]; change: [config: Config] }>();
const fields = ['rows', 'columns', 'values'] as const;
const container = ref(typeof window !== 'undefined' ? window.innerWidth : 1024);
const rawWidth = ref(readStoredWidth());
const maxWidth = computed(() => clampSummaryWidth(Number.MAX_SAFE_INTEGER, container.value));
const panelWidth = computed(() => clampSummaryWidth(rawWidth.value, container.value));
const resizing = ref(false);
let resizeObserver: ResizeObserver | undefined;
let dragStart: { x: number; width: number } | undefined;
const rootPanel = ref<{ $el?: HTMLElement }>();
function updateContainer() {
  const parent = rootPanel.value?.$el?.parentElement;
  if (parent && parent.clientWidth > 0) container.value = parent.clientWidth;
  else if (typeof window !== 'undefined') container.value = window.innerWidth;
}
function setPanelWidth(next: number) {
  const clamped = clampSummaryWidth(next, container.value);
  rawWidth.value = clamped;
  storeWidth(clamped);
}
function onResizeMove(event: PointerEvent) {
  if (!dragStart) return;
  setPanelWidth(dragStart.width + (dragStart.x - event.clientX));
}
function stopResize() {
  if (!dragStart) return;
  dragStart = undefined;
  resizing.value = false;
  window.removeEventListener('pointermove', onResizeMove);
  window.removeEventListener('pointerup', stopResize);
  window.removeEventListener('pointercancel', stopResize);
}
function startResize(event: PointerEvent) {
  if (event.button !== 0) return;
  event.preventDefault();
  updateContainer();
  dragStart = { x: event.clientX, width: panelWidth.value };
  resizing.value = true;
  window.addEventListener('pointermove', onResizeMove);
  window.addEventListener('pointerup', stopResize);
  window.addEventListener('pointercancel', stopResize);
}
function resizeKey(event: KeyboardEvent) {
  const step = event.shiftKey ? 64 : 24;
  if (event.key === 'ArrowLeft') setPanelWidth(panelWidth.value + step);
  else if (event.key === 'ArrowRight') setPanelWidth(panelWidth.value - step);
  else if (event.key === 'Home') setPanelWidth(SUMMARY_MIN_WIDTH);
  else if (event.key === 'End') setPanelWidth(maxWidth.value);
  else return;
  event.preventDefault();
  event.stopPropagation();
}
onMounted(() => {
  updateContainer();
  if (typeof window !== 'undefined') window.addEventListener('resize', updateContainer);
  const parent = rootPanel.value?.$el?.parentElement;
  if (parent && typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(updateContainer);
    resizeObserver.observe(parent);
  }
});
onBeforeUnmount(() => {
  stopResize();
  resizeObserver?.disconnect();
  if (typeof window !== 'undefined') window.removeEventListener('resize', updateContainer);
});
const config = ref<Config>({ ...(props.initial ?? suggest(props.headings)) });
const result = shallowRef<Aggregate>();
const others = shallowRef<Aggregate[]>([]);
const chart = plainChart();
const formulaName = ref(config.value.calculated?.name ?? 'Total');
const expression = ref(config.value.calculated?.expression ?? '');
const dirty = computed(
  () =>
    config.value.calculated?.name !== formulaName.value.trim() || config.value.calculated?.expression !== expression.value.trim(),
);
const saving = ref(false),
  saved = ref('');
function applyFormula() {
  const calculated = { name: formulaName.value.trim(), expression: expression.value.trim() };
  const c = config.value;
  config.value = { ...c, values: -1, calculated, calc: c.calc === 'count' ? 'sum' : c.calc };
}
async function saveExcel() {
  const c = config.value;
  const snapshot = turn;
  if (!props.compute || !c.calculated || !result.value || dirty.value || saving.value) return;
  saving.value = true;
  saved.value = '';
  try {
    const choice = await call('pickSave', { name: (props.name ?? 'Sheet').replace(/\.[^.]+$/, '') + '-calculated.xlsx' });
    if (!choice || snapshot !== turn || config.value !== c || dirty.value) return;
    const ok = await props.compute(c, c.calculated, choice.grant);
    if (ok && snapshot === turn) saved.value = 'Saved a checked Excel copy.';
  } catch (e) {
    saved.value = readFailure(e);
  } finally {
    saving.value = false;
  }
}
const error = ref(''),
  copied = ref(''),
  first = ref(0);
let turn = 0;
const page = 20;
const label = (i: number) =>
  i === 0 ? 'All rows' : i === -1 ? (config.value.calculated?.name ?? 'Calculation') : (props.headings[i - 1] ?? '');
const title = computed(
  () =>
    (config.value.calc === 'count' ? 'Count' : label(config.value.values)) +
    ' by ' +
    label(config.value.rows) +
    (config.value.columns ? ' and ' + label(config.value.columns) : ''),
);
const more = computed(() => config.value.more ?? []);
const currencyColumn = computed(
  () => props.headings.findIndex((name) => /^(currency|currency code|ccy)$/i.test(name.trim())) + 1,
);
const mixedCurrencies = computed(
  () =>
    (config.value.calc !== 'count' && result.value?.mixedCurrencies) ||
    others.value.some((answer, i) => more.value[i]?.calc !== 'count' && answer.mixedCurrencies),
);
const called = (values: number, calc: Calc) =>
  calc === 'count' ? 'Count' : (percent(calc) ? '% ' : calcs.find((c) => c.id === calc)!.label + ' of ') + label(values);
const figures = computed(() => {
  const answer = result.value;
  if (!answer) return;
  const all = [{ values: config.value.values, calc: config.value.calc, answer }];
  others.value.forEach((a, i) => all.push({ ...more.value[i]!, answer: a }));
  return together(
    all.map((m) => ({ name: called(m.values, m.calc), calc: m.calc, answer: m.answer })),
    !!config.value.columns,
  );
});
const rows = computed(() => figures.value?.rows.slice(first.value, first.value + page) ?? []);
function addValue() {
  const c = config.value;
  const used = c.calc === 'count' && !more.value.length ? 'sum' : 'average';
  config.value = { ...c, more: [...more.value, { values: Math.max(1, c.values), calc: used }] };
}
function setValue(i: number, next: { values?: number; calc?: Calc }) {
  config.value = { ...config.value, more: more.value.map((m, j) => (j === i ? { ...m, ...next } : m)) };
}
function dropValue(i: number) {
  config.value = { ...config.value, more: more.value.filter((_, j) => j !== i) };
}
const formatted = new Intl.NumberFormat(undefined, { maximumFractionDigits: 4 });
function display(n: number | null, calc: Calc = config.value.calc) {
  if (n == null) return '—';
  return formatted.format(n) + (percent(calc) ? '%' : '');
}
watch(
  [() => ({ ...config.value }), () => props.scope, currencyColumn] as const,
  async ([c, , currency]) => {
    const id = ++turn;
    result.value = undefined;
    others.value = [];
    first.value = 0;
    error.value = copied.value = '';
    emit('change', c);
    try {
      saved.value = '';
      if (c.values === -1 && (!c.calculated || dirty.value || c.calc === 'count')) return;
      const { more, ...main } = c;
      if (currency) main.currencyColumn = currency;
      const answer =
        c.values === -1 && props.compute && c.calculated ? await props.compute(main, c.calculated) : await props.run(main);
      const rest: Aggregate[] = [];
      // One after the other, so a very large file is read by one of them at a time.
      for (const m of more ?? []) {
        if (id !== turn || !answer) return;
        const next = await props.run({ ...main, calculated: undefined, ...m });
        if (!next) return;
        rest.push(next);
      }
      if (id !== turn) return;
      others.value = rest;
      result.value = answer;
    } catch (e) {
      if (id === turn) error.value = e instanceof Error && e.message.startsWith('Filter the rows') ? e.message : readFailure(e);
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => ++turn);
function detail(row: string | null, column: string | null) {
  if (!config.value.rows) row = null;
  const { more: _, ...main } = config.value;
  emit('detail', { config: main, row, column });
}
/** What a number stands for, for a person who cannot see its row and column. */
function shows(row: string | null, j: number, n: number) {
  const head = figures.value!.heads[j]!;
  const parts = [row == null ? 'Total' : row || 'empty'];
  if (head.column != null || more.value.length) parts.push(head.text === '(Empty)' ? 'empty' : head.text);
  return 'Show rows for ' + [...parts, display(n, head.calc)].join(', ');
}
function summaryRows() {
  const p = figures.value;
  if (!p) return;
  const line = (name: string, cells: (number | null)[]) => [name, ...cells.map((n, i) => display(n, p.heads[i]!.calc))];
  return [
    [label(config.value.rows), ...p.heads.map((h) => h.text)],
    ...p.rows.map((r) => line(r.label, r.cells)),
    line('Total', p.totals),
  ];
}
function asSheet(event: MouseEvent) {
  const p = figures.value;
  if (!p) return;
  const headers = [label(config.value.rows), ...p.heads.map((h) => h.text)];
  // Keep the underlying numbers instead of parsing rounded, localised labels.
  const text = (value: number | null, i: number) => (value == null ? '' : String(value) + (percent(p.heads[i]!.calc) ? '%' : ''));
  const rows = [...p.rows, { label: 'Total', cells: p.totals }].map((r, i) => ({
    sourceRow: i + 2,
    cells: [r.label, ...r.cells.map(text)],
  }));
  const table: DataTable = {
    sourceKind: 'clipboard',
    sourceName: title.value,
    sheetName: 'Summary',
    availableSheets: [],
    dateConvention: 'auto',
    encoding: 'utf-8',
    delimiter: null,
    warnings: [],
    headers,
    rows,
    columns: headers.map((name, index) => {
      const values = rows.map((r) => r.cells[index]!);
      return {
        name,
        index,
        inferred: index && !percent(p.heads[index - 1]!.calc) ? 'decimal' : 'text',
        emptyCount: values.filter((v) => !v).length,
        hasLeadingZeros: values.some((v) => /^0\d/.test(v)),
        hasLongDigits: values.some((v) => /^\d{16,}$/.test(v)),
      };
    }),
  };
  const id = activeId.value;
  openReviewedTable(table, undefined, true);
  rememberOrigin({ id, focus: event.currentTarget instanceof HTMLElement ? event.currentTarget : undefined });
}
async function copy() {
  const matrix = summaryRows();
  if (!matrix) return;
  const text = gridText(
    { firstRow: 1, firstColumn: 1, lastRow: matrix.length, lastColumn: matrix[0]!.length },
    (i, j) => matrix[i - 1]![j - 1]!,
  );
  copied.value = text && (await copyText(text)) ? 'Copied' : 'Could not copy. Check clipboard access.';
}
let dragged: (typeof fields)[number] | undefined;
function swap(field: (typeof fields)[number]) {
  if (!dragged || config.value[field] <= 0 || config.value[dragged] <= 0) return;
  const c = config.value;
  config.value = { ...c, [field]: c[dragged], [dragged]: c[field] };
  dragged = undefined;
}
</script>
<template>
  <SidePanel ref="rootPanel" class="pivot" :style="{ width: panelWidth + 'px' }" :title="props.title" @close="emit('close')">
    <div
      class="resize-handle"
      :class="{ active: resizing }"
      role="separator"
      aria-orientation="vertical"
      :aria-label="'Resize ' + props.title.toLowerCase() + ' panel'"
      title="Drag or use left and right arrows to resize"
      tabindex="0"
      :aria-valuemin="SUMMARY_MIN_WIDTH"
      :aria-valuemax="maxWidth"
      :aria-valuenow="panelWidth"
      @pointerdown="startResize"
      @keydown="resizeKey"
    />
    <div class="controls">
      <label v-for="field in fields" :key="field">
        <span>{{ field[0]!.toUpperCase() + field.slice(1) }}</span>
        <div
          class="chip"
          draggable="true"
          @dragstart="dragged = field"
          @dragover.prevent
          @drop.prevent="swap(field)"
          @dragend="dragged = undefined"
        >
          <span aria-hidden="true">⠿</span>
          <select v-model="config[field]" :aria-label="'Summary ' + field">
            <option v-if="compute && field === 'values'" :value="-1">Calculate a column…</option>
            <option v-if="field === 'rows'" :value="0">All rows</option>
            <option v-if="field === 'columns'" :value="0">None</option>
            <option v-for="(h, i) of headings" :key="i" :value="i + 1">{{ h }}</option>
          </select>
        </div>
      </label>
      <div class="pair">
        <select aria-label="Calculation" v-model="config.calc" class="select">
          <option v-for="c of calcs" :key="c.id" :value="c.id" :disabled="c.id === 'count' && config.values === -1">
            {{ c.label }}
          </option>
        </select>
        <select aria-label="Group row dates" v-model="config.period" class="select">
          <option value="display">As shown</option>
          <option value="month">By month</option>
          <option value="quarter">By quarter</option>
          <option value="year">By year</option>
        </select>
      </div>
      <template v-if="props.title === 'Summary'">
        <div v-for="(m, i) of more" :key="i" class="pair" role="group" :aria-label="'Value ' + (i + 2)">
          <select
            class="select"
            :aria-label="'Calculation of value ' + (i + 2)"
            :value="m.calc"
            @change="setValue(i, { calc: ($event.target as HTMLSelectElement).value as Calc })"
          >
            <option v-for="c of calcs" :key="c.id" :value="c.id">{{ c.label }}</option>
          </select>
          <select
            class="select"
            :aria-label="'Column of value ' + (i + 2)"
            :value="m.values"
            :disabled="m.calc === 'count'"
            @change="setValue(i, { values: Number(($event.target as HTMLSelectElement).value) })"
          >
            <option v-for="(h, j) of headings" :key="j" :value="j + 1">{{ h }}</option>
          </select>
          <button class="btn quiet icon" :aria-label="'Remove value ' + (i + 2)" title="Remove" @click="dropValue(i)">
            <AppIcon name="close" :size="15" />
          </button>
        </div>
        <button v-if="more.length + 1 < MOST_VALUES" class="btn quiet add" @click="addValue">
          <AppIcon name="plus" :size="15" /> Add a value
        </button>
      </template>
    </div>
    <form class="stack calculation" v-if="compute && config.values === -1" @submit.prevent="applyFormula">
      <label>New column name<input class="input" v-model="formulaName" required maxlength="64" :disabled="saving" /></label>
      <label
        >Formula for row 2<input
          class="input"
          placeholder="=ROUND(C2*D2, 2)"
          v-model="expression"
          required
          maxlength="512"
          :disabled="saving"
          spellcheck="false"
      /></label>
      <p class="hint">Use numbers from the same row. The formula follows the visible rows into a new Excel file.</p>
      <button class="btn" :disabled="!expression.trim() || !formulaName.trim() || saving">Calculate column</button>
      <template v-if="!dirty && result?.sample?.length">
        <p v-for="item of result.sample" :key="item.row">Row {{ item.row }} · {{ item.value }}</p>
        <button type="button" class="btn primary" :disabled="saving" @click="saveExcel">
          {{ saving ? 'Checking copy…' : 'Save as Excel' }}
        </button>
        <p v-if="saved" role="status">{{ saved }}</p>
      </template>
    </form>
    <p v-if="config.values === -1 && (dirty || config.calc === 'count')" class="hint">Calculate the column to see its summary.</p>
    <p v-else-if="error" role="alert">{{ error }}</p>
    <p v-else-if="!result" role="status">Making summary…</p>
    <p v-else-if="!result.count">No rows match. Clear a filter to see more.</p>
    <template v-else>
      <p role="status" v-if="result.skipped">{{ result.skipped.toLocaleString() }} blank or non-numeric values left out.</p>
      <p role="status" v-if="mixedCurrencies">Currencies are not converted. Use each currency’s figures separately.</p>
      <template v-if="props.title === 'Summary'">
        <SendTo v-if="figures!.rows.length <= 98 && figures!.heads.length <= 15" :title="title" :table="summaryRows" />
        <div class="matrix scroll">
          <table>
            <thead>
              <tr>
                <th :title="label(config.rows)">{{ label(config.rows) }}</th>
                <th v-for="(head, j) of figures!.heads" :key="j" :title="head.text">{{ head.text }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row of rows" :key="row.label">
                <th :title="row.label || '(Empty)'">{{ row.label || '(Empty)' }}</th>
                <td v-for="(n, j) of row.cells" :key="j">
                  <button
                    v-if="n != null"
                    :title="String(n)"
                    :aria-label="shows(row.label, j, n)"
                    @click="detail(row.label, figures!.heads[j]!.column)"
                  >
                    {{ display(n, figures!.heads[j]!.calc) }}</button><span v-else>—</span>
                </td>
              </tr>
            </tbody>
            <tfoot>
              <tr>
                <th>Total</th>
                <td v-for="(n, j) of figures!.totals" :key="j" :title="String(n ?? '')">
                  <button
                    v-if="n != null && figures!.heads[j]!.column != null"
                    :aria-label="shows(null, j, n)"
                    @click="detail(null, figures!.heads[j]!.column)"
                  >
                    {{ display(n, figures!.heads[j]!.calc) }}</button><template v-else>{{
                    display(n, figures!.heads[j]!.calc)
                  }}</template>
                </td>
              </tr>
            </tfoot>
          </table>
        </div>
        <div v-if="figures!.rows.length > page" class="row">
          <button class="btn quiet" :disabled="!first" @click="first -= page">Previous</button
          ><span>{{ first + 1 }}–{{ first + rows.length }} of {{ figures!.rows.length }}</span
          ><button class="btn quiet" :disabled="first + page >= figures!.rows.length" @click="first += page">Next</button>
        </div>
        <p class="muted">{{ result.count.toLocaleString() }} rows. Click a number to see its rows.</p>
      </template>
      <SummaryChart
        v-if="result.total != null"
        :data="result"
        :config="config"
        :title="title"
        :what="called(config.values, config.calc)"
        :edit="props.title === 'Chart'"
        :state="chart"
        :handle="handle"
        :name="name"
      />
      <div class="row wrap">
        <button class="btn" title="Open a separate sheet of these values" @click="asSheet">Open as sheet</button>
        <button class="btn" @click="copy">Copy summary</button><span role="status">{{ copied }}</span>
      </div>
    </template>
  </SidePanel>
</template>
<style scoped>
.calculation {
  gap: 8px;
  margin: 12px 0;
}
.calculation label {
  display: grid;
  gap: 4px;
}
.calculation p {
  margin: 0;
}
.pivot {
  position: relative;
  min-width: 260px;
  max-width: min(720px, calc(100% - 280px));
  flex-shrink: 0;
  font-size: 13px;
}
.resize-handle {
  position: absolute;
  left: -3px;
  top: 0;
  bottom: 0;
  width: 6px;
  cursor: col-resize;
  z-index: 10;
  touch-action: none;
}
.resize-handle::after {
  content: '';
  position: absolute;
  left: 2px;
  top: 0;
  bottom: 0;
  width: 2px;
  background: transparent;
  transition: background-color 0.12s ease;
}
.resize-handle:hover::after,
.resize-handle:focus-visible::after,
.resize-handle.active::after {
  background: var(--action);
}
.resize-handle:focus-visible {
  outline: 2px solid var(--action);
  outline-offset: -2px;
}
.pivot :deep(header) {
  padding: 8px 12px 0 16px;
  border: 0;
}
.pivot :deep(header h2) {
  font-size: 14px;
}
.pivot :deep(header + div) {
  padding-top: 4px;
}
.controls {
  display: grid;
  gap: 8px;
  margin-bottom: 12px;
}
.controls label {
  display: grid;
  grid-template-columns: 66px minmax(0, 1fr);
  align-items: center;
  color: var(--muted);
}
.chip {
  display: flex;
  align-items: center;
  background: var(--tint);
  color: var(--tint-ink);
  padding: 0 8px;
  border-radius: 7px;
  cursor: grab;
}
.chip select {
  min-width: 0;
  flex: 1;
  background: transparent;
  color: inherit;
  padding: 4px;
  border: none;
  font-weight: 550;
  font-size: 13px;
}
select option {
  background: var(--panel);
  color: var(--ink);
}
.pair {
  display: flex;
  gap: 8px;
}
.pair select {
  flex: 1;
  min-width: 0;
  padding: 4px 8px;
  min-height: 30px;
  font-size: 13px;
}
.pair .btn {
  flex: none;
}
.add {
  justify-self: start;
}
.matrix {
  width: 100%;
  min-width: 0;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 8px;
  max-height: 300px;
}
table {
  width: 100%;
  min-width: max-content;
  border-collapse: separate;
  border-spacing: 0;
  font-size: 12px;
  text-align: right;
  font-variant-numeric: tabular-nums;
}
th,
td {
  padding: 0 8px;
  height: 30px;
  vertical-align: middle;
  white-space: nowrap;
}
td {
  max-width: none;
  overflow: visible;
  text-overflow: clip;
  text-align: right;
  font-variant-numeric: tabular-nums;
}
thead th {
  position: sticky;
  top: 0;
  z-index: 2;
  background: var(--sunken);
  color: var(--muted);
  text-align: right;
  font-weight: 600;
}
th:first-child {
  position: sticky;
  left: 0;
  z-index: 1;
  text-align: left;
  background: var(--panel);
  box-shadow: 1px 0 var(--line);
  max-width: 180px;
  overflow: hidden;
  text-overflow: ellipsis;
}
thead th:first-child {
  z-index: 3;
  background: var(--sunken);
}
th:last-child,
td:last-child {
  max-width: none;
  position: sticky;
  right: 0;
  z-index: 1;
  background: var(--panel);
  box-shadow: -1px 0 var(--line);
}
thead th:last-child {
  z-index: 4;
  background: var(--sunken);
}
tfoot th,
tfoot td {
  position: sticky;
  bottom: 0;
  z-index: 2;
  background: var(--panel);
  font-weight: 600;
}
tfoot th:first-child,
tfoot td:last-child {
  z-index: 3;
}
tbody th {
  font-weight: 400;
}
tbody tr th,
tbody tr td,
tfoot tr th,
tfoot tr td {
  border-top: 1px solid var(--line);
}
td:last-child {
  font-weight: 600;
}
td button {
  display: inline-flex;
  align-items: center;
  justify-content: flex-end;
  width: 100%;
  padding: 0;
  text-align: right;
  white-space: nowrap;
  color: inherit;
  font: inherit;
  min-height: 28px;
}
td button:hover {
  text-decoration: underline;
  color: var(--action);
}
p {
  font-size: 12px;
  margin: 4px 0 12px;
}
.row {
  margin-top: 8px;
  font-size: 12px;
}
</style>
