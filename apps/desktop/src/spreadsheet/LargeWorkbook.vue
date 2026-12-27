<script setup lang="ts">
import SendTo from '@/components/work/SendTo.vue';
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { WorkbookSummary } from '@/bindings/WorkbookSummary';
import type { SheetCell } from '@/bindings/SheetCell';
import type { SheetLook } from '@/bindings/SheetLook';
import StudioHeader from '@/components/work/StudioHeader.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import WorkGrid from '@/components/grid/WorkGrid.vue';
import AppIcon from '@/components/AppIcon.vue';
import AddToNote from '@/notes/links/AddToNote.vue';
import { usePlace, backToNote } from '@/notes/jump';
import type { Place } from '@/notes/links/place';
import { columnName, gridText } from '@/components/grid/grid';
import { copyText } from '@/lib/clipboard';
import { call } from '@/lib/bridge';
import { readFailure } from './read';
import SummaryPanel from './SummaryPanel.vue';
import type { Config, Detail, Aggregate } from './summary';

interface Meta {
  name: string;
  rows: number;
  columns: number;
  heading: number;
  widths: number[];
  looks: SheetLook[];
  frozen: number;
  notices: string[];
  sourceColumns: number[];
  headings?: string[];
  book: WorkbookSummary;
}
interface Filter {
  col: number;
  op: string;
  value: string;
}
interface Sort {
  col: number;
  number: boolean;
  desc: boolean;
}
interface Row {
  row: number;
  source: number;
  values: string[];
  styles: [string, number][];
}
type Data = { data: Row[] };
const props = defineProps<{ file: OpenedFile }>();
const meta = shallowRef<Meta>(),
  error = ref(''),
  busy = ref(''),
  message = ref(''),
  partial = ref(false),
  sheet = ref('');
const screen = shallowRef<{ index: Map<number, number>; rows: Map<number, Row> }>(),
  grid = shallowRef<InstanceType<typeof WorkGrid>>();
const range = ref({ firstRow: 1, firstColumn: 1, lastRow: 1, lastColumn: 1 }),
  zoom = ref(100);
const panel = ref(''),
  needle = ref(''),
  field = ref<HTMLInputElement>(),
  value = ref(''),
  op = ref('equals'),
  numeric = ref(false);
const filters = ref<Filter[]>([]),
  sort = ref<Sort[]>([]);
const detail = shallowRef<{ source: number; cell: SheetCell; comment?: string }>(),
  stats = shallowRef<{ count: number; sum: number | null; average: number | null }>();
const config = shallowRef<Config>();
const beforeDrill = shallowRef<Filter[]>();
const headings = computed(() => labels.value.map((letter, i) => meta.value?.headings?.[i] || 'Column ' + letter));
const totalRows = ref(0);
const selected = computed(() => range.value.firstColumn);
const labels = computed(() => meta.value?.sourceColumns.map(columnName) ?? []);
let version = 0,
  turn = 0,
  alive = true,
  windowId = 0,
  readId = 0;
let want = { rows: [] as number[], columns: [] as number[] };
let fetching = false;
let pending: Place | undefined;
let timer: ReturnType<typeof setTimeout>;
function fail(e: unknown) {
  error.value = readFailure(e);
}
async function ask<T>(name: string, params: Record<string, unknown> = {}, saveGrant?: string) {
  const now = version;
  const v = (await call('runTool', {
    kind: 'table.' + name,
    handles: [props.file.handle],
    params: {
      sheet: sheet.value,
      query: { filters: filters.value, sort: sort.value },
      version,
      preview: partial.value,
      ...params,
    },
    saveGrant,
  })) as T & { version: number };
  if (alive && v.version === now && version === now) return v;
}
function store(data: Data, cols: number[]) {
  screen.value = { index: new Map(cols.map((n, i) => [n, i])), rows: new Map(data.data.map((r) => [r.row, r])) };
}
const first = (n: number) => Array.from({ length: n }, (_, i) => i + 1);
async function paint() {
  if (fetching || !meta.value || busy.value) return;
  fetching = true;
  const id = windowId,
    serial = version;
  try {
    const { rows, columns } = want;
    if (!rows.length || !columns.length) return;
    const result = await ask<Data>('window', { rows, columns });
    if (result && id === windowId) store(result, columns);
  } catch (e) {
    if (serial === version && alive) fail(e);
  } finally {
    fetching = false;
    if (id !== windowId && alive) void paint();
  }
}
function viewport(rows: number[], columns: number[]) {
  want = { rows, columns };
  ++windowId;
  if (!busy.value) void paint();
}
async function nextFilled(row: number, column: number, direction: string) {
  if (busy.value) return;
  const current = version;
  try {
    return await ask<{ row: number; column: number }>('position', { row, column, direction });
  } catch (e) {
    if (alive && current === version) fail(e);
  }
}
function rowLabel(r: number) {
  return screen.value?.rows.get(r)?.source.toString() ?? '';
}
function cell(r: number, c: number) {
  const i = screen.value?.index.get(c);
  return i == null ? '' : (screen.value?.rows.get(r)?.values[i] ?? '');
}
function look(r: number, c: number) {
  const i = screen.value?.index.get(c);
  const style = i == null ? undefined : screen.value?.rows.get(r)?.styles[i];
  const design = style && meta.value?.looks[style[1]];
  return {
    textAlign: style?.[0] === 'number' ? 'right' : 'left',
    fontWeight: design?.bold || r === meta.value?.heading ? 600 : 400,
    fontStyle: design?.italic ? 'italic' : 'normal',
    backgroundColor: design?.fill ?? undefined,
    color: design?.colour ?? (design?.fill ? '#1b263b' : undefined),
  } as const;
}
const address = computed(() => {
  const { firstRow: r, firstColumn: c, lastRow: rr, lastColumn: cc } = range.value;
  const a = rowLabel(r) || detail.value?.source,
    b = rowLabel(rr);
  if (!a || (!b && r !== rr)) return '';
  const start = labels.value[c - 1]! + a;
  return r === rr && c === cc ? start : start + ':' + labels.value[cc - 1] + (b || a);
});
const formula = computed(() =>
  detail.value?.cell?.formula
    ? '=' + detail.value.cell.formula.replace(/^=/, '')
    : (detail.value?.cell?.text ?? cell(range.value.firstRow, selected.value)),
);
const lines = computed(() => formula.value.split(/\r\n?|\n/, 3).length);
const noResult = computed(() => {
  const cell = detail.value?.cell;
  return cell?.formula != null && !cell.text && cell.doubtful;
});
const notices = computed(() => [...new Set([...(meta.value?.book.notices ?? []), ...(meta.value?.notices ?? [])])].join(' '));
async function showSelection() {
  detail.value = undefined;
  stats.value = undefined;
  const token = ++readId;
  if (!meta.value?.rows || busy.value) return;
  const a = range.value;
  try {
    const info = await ask<{ source: number; cell: SheetCell; comment?: string }>('cell', {
      row: a.firstRow,
      column: a.firstColumn,
    });
    if (token !== readId || !info) return;
    detail.value = info;
    if (a.firstRow !== a.lastRow || a.firstColumn !== a.lastColumn) {
      const result = await ask<NonNullable<typeof stats.value>>('selection', { range: a });
      if (token === readId) stats.value = result;
    }
  } catch (e) {
    if (token === readId && alive) fail(e);
  }
}
watch(range, () => {
  detail.value = undefined;
  stats.value = undefined;
  ++readId;
  clearTimeout(timer);
  timer = setTimeout(() => void showSelection(), 80);
});
function snapshot() {
  const el = grid.value?.$el as HTMLElement | undefined;
  return {
    range: { ...range.value },
    zoom: zoom.value,
    filters: filters.value,
    sort: sort.value,
    config: config.value,
    before: beforeDrill.value,
    total: totalRows.value,
    top: el?.scrollTop ?? 0,
    left: el?.scrollLeft ?? 0,
  };
}
const positions = new Map<string, ReturnType<typeof snapshot>>();
async function open(name = '') {
  if (meta.value && !partial.value) positions.set(meta.value.name, snapshot());
  const saved = positions.get(name);
  ++windowId;
  ++readId;
  after = 0;
  last = '';
  zoom.value = saved?.zoom ?? 100;
  const current = ++version;
  ++turn;
  sheet.value = name;
  config.value = undefined;
  beforeDrill.value = undefined;
  totalRows.value = 0;
  error.value = message.value = '';
  busy.value = 'Opening the first rows…';
  meta.value = undefined;
  screen.value = undefined;
  detail.value = undefined;
  panel.value = '';
  filters.value = [];
  sort.value = [];
  range.value = { firstRow: 1, lastRow: 1, firstColumn: 1, lastColumn: 1 };
  partial.value = true;
  try {
    const preview = await ask<Meta>('preview');
    if (!preview) return;
    const cols = first(Math.min(preview.columns, 24));
    const initial = await ask<Data>('window', { rows: first(Math.min(48, preview.rows)), columns: cols });
    if (!initial) return;
    store(initial, cols);
    meta.value = preview;
    busy.value = preview.rows.toLocaleString() + ' rows ready. Loading the rest…';
    await nextTick();
    const full = await ask<Meta>('open', { preview: false, query: { filters: saved?.filters ?? [], sort: saved?.sort ?? [] } });
    if (!full) return;
    partial.value = false;
    meta.value = full;
    totalRows.value = saved?.total ?? Math.max(0, full.rows - full.heading);
    if (saved) {
      filters.value = saved.filters;
      sort.value = saved.sort;
      config.value = saved.config;
      beforeDrill.value = saved.before;
      screen.value = undefined;
      await nextTick();
      if (current !== version || !alive) return;
      range.value = saved.range;
      await nextTick();
      await nextTick();
      if (current !== version || !alive) return;
      const el = grid.value?.$el as HTMLElement | undefined;
      if (el) {
        el.scrollTop = saved.top;
        el.scrollLeft = saved.left;
        el.dispatchEvent(new Event('scroll'));
      }
    }
  } catch (e) {
    if (current === version) fail(e);
  } finally {
    if (alive && current === version) {
      busy.value = '';
      await nextTick();
      if (meta.value) {
        if (pending && !partial.value) void navigate(pending);
        void paint();
        void showSelection();
      }
    }
  }
}
async function navigate(place: Place) {
  if (!place.cells) return;
  pending = place;
  if (!meta.value || busy.value) return;
  if (place.sheet && place.sheet !== meta.value.name && !/\.[ct]sv$/i.test(props.file.name)) return void open(place.sheet);
  pending = undefined;
  const at = async (address: string) => {
    const parts = /^([A-Z]+)(\d+)$/.exec(address);
    if (!parts) return;
    const col = labels.value.indexOf(parts[1]!) + 1;
    const result = await ask<{ row: number | null }>('position', { source: Number(parts[2]) });
    if (col && result?.row) return [result.row, col] as const;
  };
  try {
    const [from, to] = place.cells.split(':');
    const a = await at(from!),
      b = to ? await at(to) : a;
    if (!a || !b) {
      error.value = 'That place is hidden. Clear filters or check the sheet.';
      return;
    }
    grid.value?.select(...a);
    if (to) grid.value?.select(...b, true);
    grid.value?.focus();
  } catch (e) {
    fail(e);
  }
}
const linked = usePlace(
  () => props.file.handle,
  (p) => void navigate(p),
);
function stop() {
  ++version;
  ++turn;
  busy.value = '';
  void call('runTool', { kind: 'table.cancel', handles: [props.file.handle], params: {} }).catch(fail);
  message.value = 'Stopped. Your file is unchanged.';
}
onBeforeUnmount(() => {
  alive = false;
  ++version;
  ++turn;
  clearTimeout(timer);
  void call('runTool', { kind: 'table.close', handles: [props.file.handle], params: {} }).catch(() => {});
});
function show(name: string) {
  panel.value = panel.value === name ? '' : name;
  if (panel.value === 'Find') void nextTick(() => field.value?.focus());
}
async function action(label: string, f: () => Promise<void>) {
  if (busy.value) return;
  error.value = message.value = '';
  const own = ++turn;
  busy.value = label;
  try {
    await f();
  } catch (e) {
    if (own === turn) fail(e);
  } finally {
    if (alive && own === turn) {
      busy.value = '';
      void paint();
      void showSelection();
    }
  }
}
function apply(next: Filter[], ordering: Sort[], done?: () => void) {
  void action('Applying view…', async () => {
    ++version;
    const data = await ask<{ rows: number; heading: number }>('view', { query: { filters: next, sort: ordering } });
    if (!data || !meta.value) return;
    filters.value = next;
    sort.value = ordering;
    meta.value = { ...meta.value, rows: data.rows, heading: data.heading };
    screen.value = undefined;
    await nextTick();
    grid.value?.select(1, selected.value);
    beforeDrill.value = undefined;
    done?.();
  });
}
const calculate: import('./summary').Compute = (config, calculated, grant) =>
  ask<Aggregate>(grant ? 'xlsx' : 'summary', { config, calculated }, grant);
function summarize(fields: Config) {
  return ask<Aggregate>('summary', { config: fields });
}
function detailRows({ config: c, row, column }: Detail) {
  const previous = filters.value;
  const next = previous.slice();
  if (row !== null) next.push({ col: c.rows, op: c.period, value: row });
  if (column !== null) next.push({ col: c.columns, op: 'display', value: column });
  apply(next, sort.value, () => {
    beforeDrill.value = previous;
    panel.value = '';
    grid.value?.focus();
  });
}
function filter() {
  const col = selected.value;
  const rest = filters.value.filter((f) => f.col !== col);
  apply([...rest, { col, op: op.value, value: value.value }], sort.value);
}
function order(desc: boolean) {
  const col = selected.value;
  apply(filters.value, [...sort.value.filter((s) => s.col !== col).slice(-4), { col, number: numeric.value, desc }]);
}
let last = '',
  after = 0;
function find() {
  if (!needle.value) return;
  void action('Finding matches…', async () => {
    const text = needle.value;
    const result = await ask<{ count: number; row: number; column: number }>('find', {
      needle: text,
      after: last === text ? after : 0,
    });
    if (!result) return;
    message.value = result.count.toLocaleString() + ' matches';
    if (result.count) {
      grid.value?.select(result.row, result.column);
      last = text;
      after = (result.row - 1) * meta.value!.columns + result.column;
    }
  });
}
async function selectionRows() {
  const a = range.value;
  const h = a.lastRow - a.firstRow + 1,
    w = a.lastColumn - a.firstColumn + 1;
  if (h > 100 || w > 16 || h * w > 1000) return;
  const data = await ask<Data>('window', {
    copy: true,
    rows: first(h).map((i) => a.firstRow + i - 1),
    columns: first(w).map((i) => a.firstColumn + i - 1),
  });
  if (!data || data.data.length !== h) return;
  return data.data.map((r) => r.values);
}
async function copy(event: Event) {
  event.preventDefault();
  const a = range.value;
  const h = a.lastRow - a.firstRow + 1,
    w = a.lastColumn - a.firstColumn + 1;
  if (h > 512 || w > 256 || w * h > 16384) {
    error.value = 'Select a smaller range to copy, or save the visible rows.';
    return;
  }
  try {
    const data = await ask<Data>('window', {
      copy: true,
      rows: first(h).map((i) => a.firstRow + i - 1),
      columns: first(w).map((i) => a.firstColumn + i - 1),
    });
    if (!data) return;
    const text = gridText(a, (r, c) => data.data[r - a.firstRow]!.values[c - a.firstColumn]!);
    if (text == null || !(await copyText(text))) error.value = 'Could not copy the selected cells.';
  } catch (e) {
    fail(e);
  }
}
function save() {
  void action('Saving visible rows…', async () => {
    const choice = await call('pickSave', { name: props.file.name.replace(/\.[^.]+$/, '') + '-visible.csv' });
    if (!choice) return;
    if (await ask('csv', {}, choice.grant)) message.value = 'Saved a CSV copy of the visible rows.';
  });
}
const menus = computed(() => ({
  File: [{ label: 'Save visible rows as CSV', run: save, disabled: !!busy.value || partial.value }],
  View: [
    { label: 'Find', run: () => show('Find') },
    { label: 'Fit sheet to 100%', run: () => (zoom.value = 100) },
  ],
  Data: [
    { label: 'Filter and sort', run: () => show('Filter') },
    { label: 'Summary', run: () => show('Summary'), disabled: partial.value || !meta.value?.columns },
    { label: 'Chart', run: () => show('Chart'), disabled: partial.value || !meta.value?.columns },
    { label: 'Original order', run: () => apply([], []) },
  ],
}));
function shortcut(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
    e.stopPropagation();
    e.preventDefault();
    show('Find');
  }
}
void open(pending?.sheet);
</script>
<template>
  <section class="book" @keydown="shortcut">
    <StudioHeader kind="sheet" :name="file.name" :state="partial ? 'First rows · Read only' : 'Read only'" :menus="menus">
      <template #actions
        ><button v-if="linked" class="btn" @click="backToNote(file.handle)">Back to note</button
        ><button class="btn primary" :disabled="partial || !!busy" @click="save">
          <AppIcon name="save" :size="16" />Save visible rows as CSV
        </button></template
      >
      <template #toolbar>
        <button class="icon-btn" title="Zoom out" aria-label="Zoom out" :disabled="zoom <= 70" @click="zoom -= 10">
          <AppIcon name="minus" />
        </button>
        <button class="btn quiet" title="Reset zoom" @click="zoom = 100">{{ zoom }}%</button>
        <button class="icon-btn" title="Zoom in" aria-label="Zoom in" :disabled="zoom >= 200" @click="zoom += 10">
          <AppIcon name="plus" />
        </button>
        <span class="separator" />
        <button class="btn quiet" :aria-pressed="panel === 'Filter'" @click="show('Filter')">Filter</button>
        <button
          v-if="meta?.columns"
          class="btn quiet"
          :disabled="partial || !!busy"
          :aria-pressed="panel === 'Summary'"
          @click="show('Summary')"
        >
          <AppIcon name="table" :size="16" />Summary
        </button>
        <button
          v-if="meta?.columns"
          class="btn quiet"
          :disabled="partial || !!busy"
          :aria-pressed="panel === 'Chart'"
          @click="show('Chart')"
        >
          <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M1 14h14M4 12V6m4 6V2m4 10V4" stroke="currentColor" fill="none" /></svg
          >Chart
        </button>
        <button v-if="beforeDrill" class="btn" :disabled="!!busy" @click="apply(beforeDrill, sort, () => (panel = 'Summary'))">
          Back to summary
        </button>
        <button v-if="filters.length || sort.length" class="btn quiet" @click="apply([], [])">Original order</button>
        <SendTo
          v-if="meta && address && !partial"
          :file="file"
          :sheet="meta.name"
          :cells="address"
          :rows="selectionRows"
          :can-link-table="!sort.length && !filters.length"
        />
        <AddToNote
          v-if="meta && address && !partial"
          :file="file"
          :sheet="meta.name"
          :cells="address"
          :can-link-table="!sort.length && !filters.length"
        />
        <div class="grow" />
        <button class="btn quiet" :aria-pressed="panel === 'Find'" @click="show('Find')">
          <AppIcon name="search" :size="16" />Find
        </button>
      </template>
    </StudioHeader>
    <div v-if="busy" class="row info" role="status">{{ busy }}<button class="btn quiet" @click="stop">Cancel</button></div>
    <div v-if="error || message" class="row info" :role="error ? 'alert' : 'status'">
      {{ error || message }}<button v-if="!busy && partial" class="btn" @click="open(sheet)">Try again</button>
    </div>
    <template v-if="meta">
      <div class="formula row">
        <strong>{{ address }}</strong><i>ƒx</i>
        <textarea aria-label="Value or formula" readonly wrap="off" :rows="lines" :value="formula" />
        <span v-if="detail?.comment" class="clip">{{ detail.comment }}</span>
      </div>
      <div v-if="noResult" class="info" role="status">This formula has no saved result.</div>
      <div v-if="notices" class="info notices scroll">{{ notices }}</div>
      <div class="area">
        <WorkGrid
          v-if="meta.rows && meta.columns"
          :key="meta.name"
          ref="grid"
          :rows="meta.rows"
          :columns="meta.columns"
          :row-label="rowLabel"
          :column-label="(c) => labels[c - 1]!"
          :label="meta.name"
          :cell="cell"
          :next-filled="nextFilled"
          :widths="meta.widths"
          :zoom="zoom"
          :frozen-rows="meta.heading"
          :frozen-columns="meta.frozen"
          v-model:selection="range"
          @viewport="viewport"
          @copy="copy"
        >
          <template #cell="{ row, column, text }"
            ><span class="entry clip" :class="{ waiting: !screen?.rows.has(row) }" :style="look(row, column)">
              <button
                v-if="row === meta.heading"
                class="filter-heading"
                tabindex="-1"
                :aria-label="'Filter ' + (text || labels[column - 1])"
                @pointerdown.stop.prevent
                @click.stop="
                  grid?.select(row, column);
                  panel = 'Filter';
                "
              >
                <AppIcon name="chevron-down" :size="14" /></button
              >{{ text }}
            </span></template
          >
        </WorkGrid>
        <p v-else class="info">This sheet is empty.</p>
        <SummaryPanel
          v-if="panel === 'Summary' || panel === 'Chart'"
          :title="panel"
          :scope="meta"
          :headings="headings"
          :handle="file.handle"
          :name="file.name"
          :initial="config"
          :run="summarize"
          :compute="/\.[ct]sv$/i.test(file.name) && meta.heading === 1 ? calculate : undefined"
          @change="config = $event"
          @detail="detailRows"
          @close="panel = ''"
        />
        <SidePanel v-else-if="panel" :title="panel" @close="panel = ''">
          <form v-if="panel === 'Find'" class="stack" @submit.prevent="find">
            <label>Find in sheet<input ref="field" class="input" v-model="needle" maxlength="1024" /></label
            ><button class="btn" :disabled="!!busy || !needle">Find next</button>
          </form>
          <div v-else class="stack">
            <strong>Column {{ labels[selected - 1] }}</strong>
            <label
              >Condition<select v-model="op" class="input">
                <option value="equals">Equals</option>
                <option value="contains">Contains</option>
                <option value="empty">Empty</option>
                <option value="filled">Not empty</option>
                <option value="greater">Greater than</option>
                <option value="less">Less than</option>
                <option value="duplicate">Duplicate</option>
              </select></label
            >
            <label v-if="!['empty', 'filled', 'duplicate'].includes(op)">Value<input class="input" v-model="value" /></label>
            <button class="btn" :disabled="!!busy" @click="filter">Apply filter</button>
            <label><input type="checkbox" v-model="numeric" />Sort as numbers</label>
            <button class="btn" :disabled="!!busy" @click="order(false)">Sort ascending</button>
            <button class="btn" :disabled="!!busy" @click="order(true)">Sort descending</button>
            <p v-for="(f, i) of filters" :key="i">{{ labels[f.col - 1] }} · {{ f.op }} {{ f.value }}</p>
          </div>
        </SidePanel>
      </div>
      <footer class="row">
        <button
          v-for="s of meta.book.sheets"
          :key="s.name"
          :disabled="!!busy"
          :aria-pressed="s.name === meta.name"
          class="btn quiet"
          @click="s.name !== meta.name && open(s.name)"
        >
          {{ s.name }}{{ s.hidden ? ' · Hidden' : '' }}
        </button>
        <div class="grow" />
        <span
          >{{ Math.max(meta.rows - meta.heading, 0).toLocaleString()
          }}{{ filters.length ? ' of ' + totalRows.toLocaleString() : '' }} rows</span
        ><template v-if="stats"
          ><span v-if="stats.sum != null"
            >Sum {{ stats.sum.toLocaleString() }} · Average {{ stats.average?.toLocaleString() }}</span
          ><span>Count {{ stats.count }}</span></template
        >
      </footer>
    </template>
  </section>
</template>
<style scoped>
.book {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  background: var(--panel);
}
.area {
  display: flex;
  min-height: 0;
  flex: 1;
}
.area :deep(.work-grid) {
  flex: 1;
  min-width: 0;
}
.area :deep([role='gridcell']) {
  padding: 0;
}
.filter-heading {
  float: right;
  color: inherit;
  height: 100%;
}
.entry {
  padding: 0 8px;
  height: 100%;
  align-content: center;
  display: block;
  width: 100%;
}
.waiting {
  background: var(--sunken);
  border-radius: 4px;
  height: 7px;
  max-width: 70%;
}
.formula,
footer,
.info {
  font-size: 13px;
  border-bottom: 1px solid var(--line);
  padding: 0 16px;
  min-height: 36px;
}
.info {
  padding: 5px 16px;
  background: var(--canvas);
}
.info[role='status'] {
  border-top: 2px solid var(--action);
}
.formula strong {
  min-width: 80px;
  border-right: 1px solid var(--line);
}
.notices {
  max-height: 72px;
}
.formula textarea {
  min-width: 0;
  resize: vertical;
  font: inherit;
  line-height: 1.35;
  background: transparent;
  color: inherit;
  border: none;
  flex: 1;
}
footer button[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
  box-shadow: inset 0 2px var(--action);
  border-radius: 0;
}
footer {
  overflow-x: auto;
  border-top: 1px solid var(--line);
  white-space: nowrap;
  gap: 14px;
}
footer button[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
  box-shadow: inset 0 2px var(--action);
}
</style>
