<script setup lang="ts">
import { windowEditor, type State } from './windowEditor';
import { contrast, highlightRange, type Highlight } from './highlight';
import type { Style } from './edit';
import SheetLayout from './SheetLayout.vue';
import WindowActions from './WindowActions.vue';
import { useShortcuts } from '@/lib/shortcuts';
import GiveBack from './GiveBack.vue';
import { fit, numeric as looksNumeric, rememberSample } from './presentation';
import { settings } from '@/lib/store';
const fitted = ref<number[]>([]);
import FormulaHints from './FormulaHints.vue';
import FormatCells from './FormatCells.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import SendTo from '@/components/work/SendTo.vue';
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { DataTable } from '@/bindings/DataTable';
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
  state?: State;
  name: string;
  rows: number;
  usedRows?: number;
  columns: number;
  heading: number;
  widths: number[];
  looks: SheetLook[];
  frozen: number;
  frozenRows?: number;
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
  styles: [string, number, boolean?][];
  extra?: Record<number, Style>;
}
type Data = { data: Row[] };
const props = defineProps<{ id?: string; embedded?: boolean; file: OpenedFile }>();
const emit = defineEmits<{
  replaced: [file: OpenedFile];
  compare: [data?: DataTable, right?: { file: OpenedFile; table: DataTable }];
}>();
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
const replacement = ref(''),
  choices = ref<string[]>([]),
  confirmed = ref(false),
  loadingChoices = ref(false);
watch([panel, () => range.value.firstColumn, partial], async ([current, column], _, onCleanup) => {
  loadingChoices.value = false;
  if (current !== 'Filter') return;
  value.value = filters.value.find((f) => f.col === column)?.value ?? '';
  choices.value = [];
  if (partial.value) {
    loadingChoices.value = true;
    return;
  }
  if (!meta.value || meta.value.rows > 512 || !meta.value.state) return;
  loadingChoices.value = true;
  let active = true;
  onCleanup(() => {
    active = false;
  });
  try {
    const result = await ask<{ choices: string[] }>('view', { choices: column });
    if (active) choices.value = result?.choices ?? [];
  } catch {
    /* The free text field remains available. */
  } finally {
    if (active) loadingChoices.value = false;
  }
});
const filters = ref<Filter[]>([]),
  sort = ref<Sort[]>([]);
const detail = shallowRef<{ source: number; cell: SheetCell; style?: Style; comment?: string }>(),
  stats = shallowRef<{ count: number; sum: number | null; average: number | null }>();
const config = shallowRef<Config>();
const beforeDrill = shallowRef<Filter[]>();
const headings = computed(() => labels.value.map((letter, i) => meta.value?.headings?.[i] || 'Column ' + letter));
const totalRows = ref(0);
const selected = computed(() => range.value.firstColumn);
const labels = computed(() => meta.value?.sourceColumns.map(columnName) ?? []);
const editor = windowEditor({
  id: props.id,
  file: props.file,
  range,
  grid,
  detail,
  error,
  busy,
  message,
  ask,
  sheet: () => meta.value?.name ?? '',
  allowed: () => !!meta.value && !partial.value && !meta.value.book.sheets.some((s) => s.hidden && s.name === meta.value?.name),
  replaced: (file) => emit('replaced', file),
  refresh: async (data) => {
    if (!meta.value) return;
    ++version;
    ++windowId;
    ++readId;
    pendingView = pendingSelection = false;
    clearTimeout(timer);
    meta.value = {
      ...meta.value,
      rows: data.rows,
      usedRows: data.usedRows,
      heading: data.heading,
      ...(data.columns !== undefined ? { columns: data.columns } : {}),
      ...(data.sourceColumns !== undefined ? { sourceColumns: data.sourceColumns } : {}),
      ...(data.widths !== undefined ? { widths: data.widths } : {}),
      ...(data.headings !== undefined ? { headings: data.headings } : {}),
      ...(data.frozen !== undefined ? { frozen: data.frozen } : {}),
      ...(data.frozenRows !== undefined ? { frozenRows: data.frozenRows } : {}),
      ...(data.name !== undefined ? { name: data.name } : {}),
      ...(data.book !== undefined ? { book: data.book } : {}),
    };
    await nextTick();
    await Promise.all([paint(), showSelection()]);
  },
});
const { state, editable, locked, line, draft, changing, recovered, replace: replaceOriginal, copyLook, recoveryError } = editor;
const resolvedWidths = computed(() => {
  const widths = meta.value?.widths ?? [];
  const count = Math.max(widths.length, fitted.value.length);
  return Array.from({ length: count }, (_, i) => {
    const w = widths[i];
    return w != null && w > 0 && Number.isFinite(w) ? w : (fitted.value[i] ?? 0);
  });
});
const pinned = computed(() => {
  if (state.value?.frozenRows !== undefined || state.value?.frozen !== undefined) {
    return {
      rows: state.value.frozenRows ?? meta.value?.frozenRows ?? 0,
      columns: state.value.frozen ?? meta.value?.frozen ?? 0,
    };
  }
  const step = state.value?.steps?.find((s) => s.op === 'freeze');
  if (step) return { rows: step.rows, columns: step.columns };
  return undefined;
});
const excelFile = computed(() => /\.xls[xm]$/i.test(props.file.name));
const isStreaming = computed(() => (meta.value?.rows ?? 0) > 50000 || props.file.bytes > 32 * 1024 * 1024);
const hasFilterOrSort = computed(() => !!(filters.value.length || sort.value.length));
const canQuickLayout = computed(
  () => excelFile.value && editable.value && !locked.value && !draft.value && !hasFilterOrSort.value,
);
function currentLayoutCoords() {
  const r = Number(rowLabel(range.value.firstRow)) || detail.value?.source || 0;
  const c = meta.value?.sourceColumns[range.value.firstColumn - 1] ?? 0;
  const lastR = Number(rowLabel(range.value.lastRow)) || r;
  const lastC = meta.value?.sourceColumns[range.value.lastColumn - 1] ?? c;
  return { r, c, lastR, lastC };
}
const currentStyle = computed<Style>(() => {
  const design = meta.value?.looks[detail.value?.cell?.look ?? -1];
  const style: Style = {};
  if (design) {
    style.bold = design.bold;
    style.italic = design.italic;
    if (design.fill) style.fill = design.fill;
    if (design.colour) style.colour = design.colour;
    if (design.font) style.font = design.font;
    if (design.size >= 6 && design.size <= 96) style.size = Math.round(design.size);
    if (['left', 'center', 'right'].includes(design.align)) style.align = design.align as Style['align'];
  }
  return { ...style, ...detail.value?.style };
});
async function highlight(rule: Highlight) {
  await editor.run(async () => {
    const area = range.value;
    const h = area.lastRow - area.firstRow + 1,
      w = area.lastColumn - area.firstColumn + 1;
    if (h > 512 || w > 256 || w * h > 10000) throw Error('Select up to 512 rows, 256 columns and 10,000 cells.');
    const data = await ask<Data>('window', {
      copy: true,
      rows: first(h).map((i) => area.firstRow + i - 1),
      columns: first(w).map((i) => area.firstColumn + i - 1),
    });
    if (!data) return;
    const matches = highlightRange(
      area,
      (r, c) => {
        const row = data.data[r - area.firstRow],
          idx = c - area.firstColumn;
        if (!row) return;
        const text = row.values[idx] ?? '';
        return { text, raw: text, kind: row.styles[idx]?.[0] ?? 'text' };
      },
      rule,
    );
    if (!matches.length) throw Error('No cells match. Choose another condition or selection.');
    await editor.change(matches.map(({ r, c, style }) => ({ row: r, column: c, style })));
    message.value = 'Highlighted ' + matches.length.toLocaleString() + (matches.length === 1 ? ' cell.' : ' cells.');
  });
}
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
async function ask<T>(name: string, params: Record<string, unknown> = {}, saveGrant?: string, others: string[] = []) {
  const now = version;
  const v = (await call('runTool', {
    kind: 'table.' + name,
    handles: [props.file.handle, ...others],
    params: {
      sheet: sheet.value,
      query: { filters: filters.value, sort: sort.value },
      version,
      preview: partial.value,
      revision: state.value?.revision,
      ...params,
    },
    saveGrant,
  })) as T & { version: number };
  if (alive && v.version === now && version === now) return v;
}
function store(data: Data, cols: number[]) {
  // Grow only from windows already on screen. The grid retains manual overrides.
  if (data.data.length && data.data[0]?.row === 1) {
    const sample = fit(data.data.slice(0, 48).map((r) => r.values));
    for (const [i, c] of cols.entries()) {
      const width = sample[i] ?? 60;
      if (width > (fitted.value[c - 1] ?? 0)) fitted.value[c - 1] = width;
    }
  }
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
// Resizing while an edit is in flight must not read the previous revision.
let pendingView = false;
let pendingSelection = false;
watch(changing, (writing) => {
  if (writing || !alive) return;
  if (pendingView) void paint();
  if (pendingSelection) void showSelection();
  pendingView = pendingSelection = false;
});
function viewport(rows: number[], columns: number[]) {
  want = { rows, columns };
  ++windowId;
  if (changing.value) pendingView = true;
  else if (!busy.value) void paint();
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
function layoutRule(op: string, r: number, c: number) {
  const row = Number(rowLabel(r)),
    column = meta.value?.sourceColumns[c - 1];
  if (!column || !row) return;
  return state.value?.steps?.find(
    (s) =>
      s.op === op &&
      row >= (s.firstRow ?? 0) &&
      row <= (s.lastRow ?? 0) &&
      column >= (s.firstColumn ?? 0) &&
      column <= (s.lastColumn ?? 0),
  );
}
const dropdown = computed(() => layoutRule('choiceList', range.value.firstRow, range.value.firstColumn)?.values);
function chooseItem(event: Event) {
  const value = (event.target as HTMLSelectElement).value;
  void editor.run(() => editor.change([{ row: range.value.firstRow, column: range.value.firstColumn, kind: 'text', value }]));
}
function unverified(r: number, c: number) {
  const i = screen.value?.index.get(c);
  return i != null && screen.value?.rows.get(r)?.styles[i]?.[2];
}
function look(r: number, c: number) {
  const i = screen.value?.index.get(c);
  const style = i == null ? undefined : screen.value?.rows.get(r)?.styles[i];
  const design = { ...(style && meta.value?.looks[style[1]]), ...screen.value?.rows.get(r)?.extra?.[c] };
  const rule = layoutRule('colourRule', r, c);
  if (rule?.fill && rule.value) {
    const text = cell(r, c),
      n = Number(text);
    const match =
      rule.kind === 'contains'
        ? text.toLowerCase().includes(rule.value.toLowerCase())
        : !!text.trim() &&
          style?.[0] === 'number' &&
          Number.isFinite(n) &&
          (rule.kind === 'less' ? n < Number(rule.value) : n > Number(rule.value));
    if (match) {
      design.fill = rule.fill;
      design.colour = contrast(rule.fill);
    }
  }
  const fresh = props.file.name === 'Untitled.xlsx' && !screen.value?.rows.get(r)?.extra?.[c];
  const align = fresh ? screen.value?.rows.get(r)?.extra?.[c]?.align : design.align;
  return {
    textAlign:
      align === 'left' || align === 'right' || align === 'center'
        ? align
        : style?.[0] === 'number' || (r !== meta.value?.heading && looksNumeric(cell(r, c)))
          ? 'right'
          : 'left',
    fontSize: design.size && !fresh ? Math.max(10, Math.min(96, Math.round((design.size * zoom.value) / 100))) + 'px' : undefined,
    fontFamily: !fresh && design.font ? '"' + design.font.replace(/["\\]/g, '') + '", sans-serif' : undefined,
    whiteSpace: design.wrap ? 'pre-wrap' : undefined,
    boxShadow: design.border ? 'inset 0 0 0 1px currentColor' : undefined,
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
    const info = await ask<{ source: number; cell: SheetCell; style?: Style; comment?: string }>('cell', {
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
  timer = setTimeout(() => {
    if (changing.value) pendingSelection = true;
    else void showSelection();
  }, 80);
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
  if (changing.value || draft.value || recovered.value) return;
  if (state.value?.dirty) await editor.checkpoint();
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
  confirmed.value = false;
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
    const sample = initial.data.map((row) => row.values);
    fitted.value = fit(sample);
    if (props.file.name === 'Untitled.xlsx') fitted.value = fitted.value.map((w) => Math.max(112, w));
    if (settings.keepRecents && props.file.revision) rememberSample(props.file.revision, sample);
    store(initial, cols);
    meta.value = preview;
    busy.value = preview.rows.toLocaleString() + ' rows ready. Loading the rest…';
    await nextTick();
    const full = await ask<Meta>('open', { preview: false, query: { filters: saved?.filters ?? [], sort: saved?.sort ?? [] } });
    if (!full) return;
    partial.value = false;
    meta.value = full;
    await editor.load(
      full.state,
      Boolean(
        full.headings?.some((h) =>
          /password|passphrase|secret|token|authorization|cookie|api[ _-]?key|private[ _-]?key|bearer\s/i.test(h),
        ),
      ),
    );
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
const formulaPaste = ref('');
watch(panel, () => {
  formulaPaste.value = '';
});
async function pasteFormulas() {
  if (formulaPaste.value && !draft.value && (await editor.pasteBlock(formulaPaste.value, true))) closeTools();
}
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
    const data = await ask<{ rows: number; usedRows?: number; heading: number }>('view', {
      query: { filters: next, sort: ordering },
    });
    if (!data || !meta.value) return;
    filters.value = next;
    sort.value = ordering;
    meta.value = { ...meta.value, rows: data.rows, usedRows: data.usedRows, heading: data.heading };
    screen.value = undefined;
    await nextTick();
    grid.value?.select(1, selected.value);
    grid.value?.focus();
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
let searchTimer: ReturnType<typeof setTimeout>;
watch([needle, panel], ([text, p], _, cleanup) => {
  if (!text || p !== 'Find') return;
  searchTimer = setTimeout(() => find(), 200);
  cleanup(() => clearTimeout(searchTimer));
});
function find() {
  clearTimeout(searchTimer);
  if (!needle.value) return;
  void action('Finding matches…', async () => {
    const text = needle.value;
    const result = await ask<{ count: number; row: number; column: number }>('find', {
      needle: text,
      after: last === text ? after : 0,
    });
    if (!result) return;
    message.value = result.count === 1 ? '1 of 1' : result.count.toLocaleString() + ' matches';
    if (result.count) {
      grid.value?.select(result.row, result.column);
      if (result.count === 1) {
        const info = await ask<NonNullable<typeof detail.value>>('cell', { row: result.row, column: result.column });
        if (info) detail.value = info;
      }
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
function showSave() {
  if (!state.value?.changes && !draft.value) show('Save a copy');
  else void editor.save();
}
function toCompare(data?: DataTable, right?: { file: OpenedFile; table: DataTable }) {
  panel.value = '';
  emit('compare', data, right);
}
function closeTools() {
  panel.value = '';
  void nextTick(() => grid.value?.focus());
}
function openFind() {
  panel.value = 'Find';
  void nextTick(() => field.value?.focus());
}
function openPrint() {
  if (!draft.value && !locked.value) panel.value = 'Print';
}
useShortcuts({ find: openFind, print: openPrint });
const contextMenu = computed(() => {
  const items: { label: string; run: () => void }[] = [];
  if (canQuickLayout.value) {
    const { r, c } = currentLayoutCoords();
    if (r) {
      items.push(
        { label: 'Insert row above', run: () => void editor.layout({ op: 'insertRow', at: r }) },
        { label: 'Delete row', run: () => void editor.layout({ op: 'deleteRow', at: r }) },
        { label: 'Hide row', run: () => void editor.layout({ op: 'hideRow', at: r }) },
        { label: 'Unhide rows', run: () => void editor.layout({ op: 'unhideRow' }) },
      );
    }
    if (c && !isStreaming.value) {
      items.push(
        { label: 'Insert column left', run: () => void editor.layout({ op: 'insertColumn', at: c }) },
        { label: 'Delete column', run: () => void editor.layout({ op: 'deleteColumn', at: c }) },
        { label: 'Hide column', run: () => void editor.layout({ op: 'hideColumn', at: c }) },
        { label: 'Unhide columns', run: () => void editor.layout({ op: 'unhideColumn' }) },
      );
    }
    items.push(
      {
        label: 'Freeze panes here',
        run: () =>
          void editor.layout({
            op: 'freeze',
            rows: Math.max(0, range.value.firstRow - 1),
            columns: Math.max(0, range.value.firstColumn - 1),
          }),
      },
      { label: 'Unfreeze panes', run: () => void editor.layout({ op: 'unfreeze' }) },
    );
  }
  items.push({ label: 'Print selection', run: openPrint }, { label: 'Filter this column', run: () => show('Filter') });
  return items;
});
const menus = computed(() => {
  const { r, c, lastR, lastC } = currentLayoutCoords();
  return {
    File: [
      { label: 'Save a copy', run: showSave, disabled: locked.value || partial.value },
      { label: 'Print selection', run: openPrint, disabled: locked.value },
      {
        label: 'Replace this file…',
        run: () => {
          replaceOriginal.value = true;
        },
        disabled:
          locked.value || !state.value?.changes || !/\.xls[xm]$/i.test(props.file.name) || props.file.name === 'Untitled.xlsx',
      },
      { label: 'Save visible rows as CSV', run: save, disabled: locked.value || partial.value },
    ],
    Edit: [
      { label: 'Undo', run: () => void editor.undo(), disabled: locked.value || !state.value?.canUndo },
      { label: 'Redo', run: () => void editor.undo(true), disabled: locked.value || !state.value?.canRedo },
      { label: 'Paste formulas…', run: () => show('Paste formulas'), disabled: locked.value || !editable.value || !!draft.value },
      { label: 'Fill down', run: () => void editor.fill(), disabled: locked.value || !editable.value },
      { label: 'Fill series', run: () => void editor.fill(true), disabled: locked.value || !editable.value },
      { label: 'Clear selected cells', run: () => void editor.clear(), disabled: locked.value || !editable.value },
    ],
    Insert: excelFile.value
      ? [
          {
            label: 'Insert row above',
            run: () => void editor.layout({ op: 'insertRow', at: r }),
            disabled: !canQuickLayout.value || !r,
          },
          {
            label: 'Delete row',
            run: () => void editor.layout({ op: 'deleteRow', at: r }),
            disabled: !canQuickLayout.value || !r,
          },
          {
            label: isStreaming.value ? 'Insert column left (smaller files only)' : 'Insert column left',
            run: () => void editor.layout({ op: 'insertColumn', at: c }),
            disabled: !canQuickLayout.value || !c || isStreaming.value,
          },
          {
            label: isStreaming.value ? 'Delete column (smaller files only)' : 'Delete column',
            run: () => void editor.layout({ op: 'deleteColumn', at: c }),
            disabled: !canQuickLayout.value || !c || isStreaming.value,
          },
          { label: 'Hide row', run: () => void editor.layout({ op: 'hideRow', at: r }), disabled: !canQuickLayout.value || !r },
          { label: 'Unhide rows', run: () => void editor.layout({ op: 'unhideRow' }), disabled: !canQuickLayout.value },
          {
            label: isStreaming.value ? 'Hide column (smaller files only)' : 'Hide column',
            run: () => void editor.layout({ op: 'hideColumn', at: c }),
            disabled: !canQuickLayout.value || !c || isStreaming.value,
          },
          {
            label: isStreaming.value ? 'Unhide columns (smaller files only)' : 'Unhide columns',
            run: () => void editor.layout({ op: 'unhideColumn' }),
            disabled: !canQuickLayout.value || isStreaming.value,
          },
          {
            label: 'Freeze panes here',
            run: () =>
              void editor.layout({
                op: 'freeze',
                rows: Math.max(0, range.value.firstRow - 1),
                columns: Math.max(0, range.value.firstColumn - 1),
              }),
            disabled: !canQuickLayout.value,
          },
          { label: 'Unfreeze panes', run: () => void editor.layout({ op: 'unfreeze' }), disabled: !canQuickLayout.value },
          {
            label: 'Merge selected cells',
            run: () => void editor.layout({ op: 'merge', firstRow: r, lastRow: lastR, firstColumn: c, lastColumn: lastC }),
            disabled: !canQuickLayout.value || !r || !c || (r === lastR && c === lastC),
          },
          {
            label: 'Unmerge cells',
            run: () => void editor.layout({ op: 'unmerge', firstRow: r, lastRow: lastR, firstColumn: c, lastColumn: lastC }),
            disabled: !canQuickLayout.value || !r || !c,
          },
          { label: 'Workbook layout', run: () => show('Layout'), disabled: !editable.value },
        ]
      : [],
    Format: [{ label: 'Format cells', run: () => show('Format'), disabled: !editable.value }],
    View: [
      { label: 'Find', run: () => show('Find') },
      { label: 'Fit sheet to 100%', run: () => (zoom.value = 100) },
    ],
    Data: [
      { label: 'Compare two files', run: () => show('Compare'), disabled: locked.value },
      { label: 'Clean', run: () => show('Clean'), disabled: locked.value || !editable.value },
      { label: 'Filter and sort', run: () => show('Filter') },
      { label: 'Summary', run: () => show('Summary'), disabled: partial.value || !meta.value?.columns },
      { label: 'Chart', run: () => show('Chart'), disabled: partial.value || !meta.value?.columns },
      { label: 'Original order', run: () => apply([], []) },
    ],
  };
});
function shortcut(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
    e.stopPropagation();
    e.preventDefault();
    show('Find');
  }
}
watch(
  () => props.embedded,
  (embedded) => {
    editor.embedding(!!embedded);
    if (!embedded) void nextTick(() => grid.value?.focus());
  },
  { flush: 'post' },
);
void open(pending?.sheet);
</script>
<template>
  <section class="book" @keydown="shortcut">
    <StudioHeader kind="sheet" :name="file.name" :state="partial ? 'Opening…' : editor.label.value" :menus="menus">
      <template #actions
        ><button v-if="linked" class="btn" @click="backToNote(file.handle)">Back to note</button
        ><button class="btn primary" :disabled="locked || partial" @click="showSave">
          <AppIcon name="save" :size="16" />Save a copy
        </button></template
      >
      <template #toolbar>
        <button
          class="btn quiet"
          :disabled="locked || !!draft || !state?.canUndo"
          @click="editor.undo()"
          title="Undo"
          aria-label="Undo"
        >
          <AppIcon name="undo" :size="16" />
        </button>
        <button
          class="btn quiet"
          :disabled="locked || !!draft || !state?.canRedo"
          @click="editor.undo(true)"
          title="Redo"
          aria-label="Redo"
        >
          <AppIcon name="redo" :size="16" />
        </button>
        <span class="separator" />
        <button
          title="Fill down"
          aria-label="Fill down"
          class="btn quiet"
          :disabled="locked || !!draft || !editable"
          @click="editor.fill()"
        >
          <AppIcon name="down" :size="16" /><span class="wide-tool">Fill down</span>
        </button>
        <button
          title="Fill series"
          aria-label="Fill series"
          class="btn quiet"
          :disabled="locked || !!draft || !editable"
          @click="editor.fill(true)"
        >
          <AppIcon name="layers" :size="16" /><span class="wide-tool">Fill series</span>
        </button>
        <button
          title="Clear cells"
          aria-label="Clear cells"
          class="btn quiet"
          :disabled="locked || !!draft || !editable"
          @click="editor.clear()"
        >
          <AppIcon name="trash" :size="16" /><span class="wide-tool">Clear cells</span>
        </button>
        <button
          title="Format"
          aria-label="Format"
          class="btn quiet"
          :disabled="locked || !!draft || !editable"
          :aria-pressed="panel === 'Format'"
          @click="show('Format')"
        >
          <AppIcon name="pen" :size="16" /><span class="mid-tool">Format</span>
        </button>
        <span class="separator" />
        <button class="icon-btn" title="Zoom out" aria-label="Zoom out" :disabled="zoom <= 70" @click="zoom -= 10">
          <AppIcon name="minus" />
        </button>
        <button class="btn quiet" title="Reset zoom" @click="zoom = 100">{{ zoom }}%</button>
        <button class="icon-btn" title="Zoom in" aria-label="Zoom in" :disabled="zoom >= 200" @click="zoom += 10">
          <AppIcon name="plus" />
        </button>
        <span class="separator" />
        <button
          title="Layout"
          aria-label="Layout"
          class="btn quiet"
          v-if="excelFile"
          :disabled="locked || !editable"
          :aria-pressed="panel === 'Layout'"
          @click="show('Layout')"
        >
          <AppIcon name="grid" :size="16" /><span class="wide-tool">Layout</span>
        </button>
        <button
          title="Clean"
          aria-label="Clean"
          class="btn quiet"
          :disabled="locked || !editable"
          :aria-pressed="panel === 'Clean'"
          @click="show('Clean')"
        >
          <AppIcon name="brush" :size="16" /><span class="main-tool">Clean</span>
        </button>
        <button
          title="Compare"
          aria-label="Compare"
          class="btn quiet"
          :disabled="locked"
          :aria-pressed="panel === 'Compare'"
          @click="show('Compare')"
        >
          <AppIcon name="compare" :size="16" /><span class="mid-tool">Compare</span>
        </button>
        <button title="Filter" aria-label="Filter" class="btn quiet" :aria-pressed="panel === 'Filter'" @click="show('Filter')">
          <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M1 3h14M4 8h8M6 13h4" stroke="currentColor" fill="none" /></svg
          ><span class="main-tool">Filter</span>
        </button>
        <button
          title="Summary"
          aria-label="Summary"
          v-if="meta?.columns"
          class="btn quiet"
          :disabled="partial || !!busy"
          :aria-pressed="panel === 'Summary'"
          @click="show('Summary')"
        >
          <AppIcon name="table" :size="16" /><span class="main-tool">Summary</span>
        </button>
        <button
          title="Chart"
          aria-label="Chart"
          v-if="meta?.columns"
          class="btn quiet"
          :disabled="partial || !!busy"
          :aria-pressed="panel === 'Chart'"
          @click="show('Chart')"
        >
          <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M1 14h14M4 12V6m4 6V2m4 10V4" stroke="currentColor" fill="none" /></svg
          ><span class="main-tool">Chart</span>
        </button>
        <button
          title="Back to summary"
          aria-label="Back to summary"
          v-if="beforeDrill"
          class="btn"
          :disabled="!!busy"
          @click="apply(beforeDrill, sort, () => (panel = 'Summary'))"
        >
          <AppIcon name="left" :size="16" /><span class="wide-tool">Back to summary</span>
        </button>
        <button
          title="Original order"
          aria-label="Original order"
          v-if="filters.length || sort.length"
          class="btn quiet"
          @click="apply([], [])"
        >
          <AppIcon name="history" :size="16" /><span class="wide-tool">Original order</span>
        </button>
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
        <button
          title="Save visible rows as CSV"
          aria-label="Save visible rows as CSV"
          class="btn quiet"
          :disabled="partial || locked"
          @click="save"
        >
          <AppIcon name="save" :size="16" /><span class="wide-tool">Save visible rows as CSV</span>
        </button>
        <GiveBack :file="file" :ask="ask" :selection="range" :disabled="partial || locked || !!draft" />
        <button title="Find" aria-label="Find" class="btn quiet" :aria-pressed="panel === 'Find'" @click="show('Find')">
          <AppIcon name="search" :size="16" /><span class="mid-tool">Find</span>
        </button>
      </template>
    </StudioHeader>
    <div class="row info" role="status" v-if="editor.progress.value">
      Filling {{ editor.progress.value.toLocaleString() }} rows…<button class="btn" @click="editor.cancelFill">
        Cancel fill
      </button>
    </div>
    <div v-if="busy" class="row info" role="status">
      {{ busy }}<button v-if="!state?.changes" class="btn quiet" @click="stop">Cancel</button>
    </div>
    <div v-if="error || message" class="row info" :role="error ? 'alert' : 'status'">
      {{ error || message }}<button v-if="!busy && partial" class="btn" @click="open(sheet)">Try again</button>
    </div>
    <template v-if="meta">
      <div class="formula row">
        <strong>{{ address }}</strong><i>ƒx</i>
        <textarea
          ref="line"
          aria-label="Value or formula"
          :readonly="!draft || locked"
          wrap="off"
          :rows="lines"
          :value="draft?.text ?? formula"
          @click="!draft && editor.begin()"
          @input="draft && (draft.text = ($event.target as HTMLTextAreaElement).value)"
          @paste="editor.pasteInLine"
          @keydown="draft && editor.lineKey($event)"
        />
        <select
          class="input"
          aria-label="Choose cell value"
          v-if="dropdown && !draft"
          :disabled="locked"
          :value="formula"
          @change="chooseItem"
        >
          <option value="" disabled>Choose a value</option>
          <option v-for="name in dropdown" :key="name" :value="name">{{ name }}</option>
        </select>
        <template v-if="draft"
          ><button class="btn primary" :disabled="locked" @click="editor.commit()">Apply</button
          ><button class="btn" :disabled="locked" @click="editor.cancel">Cancel</button></template
        >
        <span v-if="detail?.comment" class="clip">{{ detail.comment }}</span>
      </div>
      <FormulaHints
        v-if="draft"
        :value="draft.text"
        @choose="
          (v) => {
            if (draft) draft.text = v;
            line?.focus();
          }
        "
      />
      <div class="info" v-if="recoveryError" role="status">{{ recoveryError }}</div>
      <div v-if="!confirmed && meta.heading > 1" class="row info">
        Row {{ meta.heading }} looks like the heading.
        <button class="btn" @click="confirmed = true">Use row {{ meta.heading }}</button>
      </div>
      <div v-if="/\.ods$/i.test(file.name)" class="info" role="status">
        Saving creates an Excel copy of this sheet’s values and your edits. Other sheets and original formulas and formatting stay
        in the ODS file.
      </div>
      <div v-if="noResult" class="info" role="status">This formula has no saved result.</div>
      <div v-else-if="detail?.cell?.formula != null && detail.cell.doubtful" class="info" role="status">
        Showing the saved result. Check this formula in Excel.
      </div>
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
          :widths="resolvedWidths"
          :zoom="zoom"
          :frozen-rows="pinned?.rows ?? (meta.frozenRows || meta.heading)"
          :frozen-columns="pinned?.columns ?? meta.frozen"
          v-model:selection="range"
          :editable="editable"
          :menu="contextMenu"
          :inert="!!draft || changing"
          @keydown="editor.key"
          @dblclick="($event.target as HTMLElement).closest('[role=gridcell]') && editor.begin()"
          @paste="editor.paste"
          @fill="editor.fill()"
          @viewport="viewport"
          @copy="copy"
        >
          <template #cell="{ row, column, text, raw }"
            ><span
              class="entry clip"
              :title="unverified(row, column) ? 'Check this formula in Excel. ' + raw : raw"
              :class="{ waiting: !screen?.rows.has(row), unverified: unverified(row, column) }"
              :style="look(row, column)"
            >
              <button
                v-if="row === meta.heading && (text || filters.some((f) => f.col === column))"
                class="filter-heading"
                tabindex="-1"
                :aria-label="'Filter ' + (text || labels[column - 1])"
                :title="'Filter ' + (text || labels[column - 1])"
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
        <FormatCells
          v-else-if="panel === 'Format'"
          :address="address"
          :look="currentStyle"
          :busy="locked || !!draft"
          :has-copy="!!copyLook"
          @apply="editor.format"
          @copy-look="copyLook = currentStyle"
          @paste-look="copyLook && editor.format(copyLook)"
          @highlight="highlight"
          @close="panel = ''"
        />
        <SheetLayout
          v-else-if="panel === 'Layout'"
          :editor="editor"
          :sheet="meta.name"
          :selection="range"
          :address="address"
          :source="Number(rowLabel(range.firstRow)) || detail?.source || 0"
          :column="meta.sourceColumns[range.firstColumn - 1] ?? 0"
          :source-last="Number(rowLabel(range.lastRow))"
          :column-last="meta.sourceColumns[range.lastColumn - 1] ?? 0"
          :filtered="!!(sort.length || filters.length)"
          :locked="locked || !!draft"
          :streaming="isStreaming"
          @close="closeTools"
        />
        <WindowActions
          v-else-if="['Compare', 'Print', 'Save a copy', 'Clean'].includes(panel)"
          :panel="panel"
          :file="file"
          :sheet="meta.name"
          :range="range"
          :address="address"
          :width="meta.columns"
          :headings="headings"
          :rows="Math.max(0, meta.rows - meta.heading)"
          :total="totalRows"
          :heading="meta.heading"
          :locked="locked"
          :editor="editor"
          :ask="ask"
          @close="closeTools"
          @compare="toCompare"
        />
        <SidePanel v-else-if="panel" :title="panel" @close="closeTools">
          <form v-if="panel === 'Paste formulas'" class="stack" @submit.prevent="pasteFormulas">
            <label
              >Formulas and values<textarea
                aria-label="Formulas and values"
                class="input"
                rows="6"
                required
                maxlength="900000"
                v-model="formulaPaste"
              />
            </label>
            <p class="hint">
              Paste cells from a trusted source. Cells beginning with = will be calculated. Use regular paste to keep formulas as
              text.
            </p>
            <button class="btn primary" :disabled="locked || !formulaPaste || !!draft">
              Paste at {{ address.split(':')[0] }}
            </button>
          </form>
          <form v-else-if="panel === 'Find'" class="stack" @submit.prevent="find">
            <label>Find in sheet<input ref="field" type="search" class="input" v-model="needle" maxlength="1024" /></label
            ><button class="btn" :disabled="!!busy || !needle">Find next</button>
            <label>Replace with<input aria-label="Replace with" class="input" v-model="replacement" maxlength="4096" /></label>
            <p class="hint">Replaces exact text in visible cells, matching case. Formulas stay intact.</p>
            <button
              type="button"
              class="btn"
              :disabled="locked || !editable || !needle"
              @click="editor.run(() => editor.update('change', { operation: 'replace', needle, replace: replacement }))"
            >
              Replace all
            </button>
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
            <label v-if="!loadingChoices && !['empty', 'filled', 'duplicate'].includes(op)"
              >Value<select class="input" aria-label="Value" v-if="op === 'equals' && choices.length" v-model="value">
                <option disabled value="">Choose a value</option>
                <option v-for="name in choices" :key="name" :value="name">{{ name }}</option></select
              ><input v-else class="input" aria-label="Value" v-model="value"
            /></label>
            <button class="btn" :disabled="!!busy || loadingChoices" @click="filter">Apply filter</button>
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
          :disabled="locked || !!draft"
          role="tab"
          :aria-label="s.name + (s.hidden ? ', Hidden' : '')"
          :aria-selected="s.name === meta.name"
          :aria-pressed="s.name === meta.name"
          class="btn quiet"
          @click="s.name !== meta.name && open(s.name)"
        >
          {{ s.name }}{{ s.hidden ? ' · Hidden' : '' }}
        </button>
        <div class="grow" />
        <span
          >{{ (meta.usedRows ?? Math.max(meta.rows - meta.heading, 0)).toLocaleString()
          }}{{ filters.length ? ' of ' + totalRows.toLocaleString() : '' }} rows</span
        ><template v-if="stats"
          ><span v-if="stats.sum != null"
            >Sum {{ stats.sum.toLocaleString() }} · Average {{ stats.average?.toLocaleString() }}</span
          ><span>Count {{ stats.count }}</span></template
        >
      </footer>
    </template>
    <ModalDialog v-if="recovered" title="Restore workbook edits?" @close="() => {}">
      <p>Restore the local recovery copy for {{ meta?.name }}? Your file has not changed.</p>
      <div class="row">
        <button class="btn primary" :disabled="locked" @click="editor.restore">Restore edits</button>
        <button class="btn" :disabled="locked" @click="editor.clearRecovery">Discard recovery copy</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="replaceOriginal" title="Replace this file?" @close="replaceOriginal = false">
      <p>
        This changes <strong>{{ file.name }}</strong> on disk. A checked backup is kept beside the original. Choose the same file
        in the save dialog to confirm.
      </p>
      <div class="row">
        <button class="btn" @click="replaceOriginal = false">Cancel</button
        ><button class="btn" @click="editor.save()">Save a copy</button>
        <button class="btn primary" @click="editor.save(true)">Replace this file</button>
      </div>
    </ModalDialog>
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
@container (max-width: 1660px) {
  .wide-tool,
  .book :deep(.commands .note-caption) {
    display: none;
  }
}
@container (max-width: 1320px) {
  .book :deep(.commands) {
    gap: 2px;
    padding-inline: 5px;
  }
  .book :deep(.commands button) {
    padding-inline: 6px;
    min-width: 30px;
  }
  .book :deep(.commands .separator) {
    margin-inline: 2px;
  }
  .book :deep(.commands .send span) {
    display: none;
  }
}
@container (max-width: 1090px) {
  .mid-tool,
  .book :deep(.commands .export-caption) {
    display: none;
  }
}
@container (max-width: 925px) {
  .book :deep(.commands button:has(.wide-tool)),
  .book :deep(.commands button:has(.mid-tool)),
  .book :deep(.commands .icon-btn) {
    width: 28px;
  }
  .book :deep(.commands button[aria-label='Clean'] .main-tool),
  .book :deep(.commands button[aria-label='Filter'] .main-tool) {
    display: none;
  }
  .book :deep(.commands) {
    gap: 1px;
  }
  .book :deep(.commands button) {
    padding-inline: 4px;
    min-width: 28px;
    gap: 3px;
  }
}
@container (max-width: 805px) {
  .main-tool {
    display: none;
  }
}
.area {
  display: flex;
  min-height: 0;
  flex: 1;
}
.area :deep(.work-grid:focus-visible) {
  outline: none;
}
.area :deep(.work-grid:focus-visible .current) {
  outline: 2px solid var(--action);
  outline-offset: -2px;
}
.book :deep(.commands button.btn) {
  padding-inline: 7px;
  gap: 4px;
}
.area :deep(.work-grid) {
  border-radius: 0;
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
.unverified {
  box-shadow: inset 0 -2px var(--warn);
  background-image: linear-gradient(225deg, var(--warn) 5px, transparent 6px);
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
