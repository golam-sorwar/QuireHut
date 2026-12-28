<script setup lang="ts">
import { windowEditor, type State } from './windowEditor';
import { contrast, drawn, highlightRange, points, type Highlight } from './highlight';
import { nameOf, sheetMenus, styleOf, type CommandId, type Handler, type Handlers } from './commands';
import { freeName, sheetTabs, type SheetStep, type SheetTab } from './tabs';
import SheetToolbar from './SheetToolbar.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import type { MenuEntry } from '@/components/work/action';
import type { Style } from './edit';
import SheetLayout from './SheetLayout.vue';
import WindowActions from './WindowActions.vue';
import { useShortcuts } from '@/lib/shortcuts';
import GiveBack from './GiveBack.vue';
import { fit, numeric as looksNumeric, rememberSample } from './presentation';
import { openTool, pickAndOpen, settings } from '@/lib/store';
const fitted = ref<number[]>([]);
import FormulaHints from './FormulaHints.vue';
import HighlightCells from './HighlightCells.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import SendTo from '@/components/work/SendTo.vue';
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { DataTable } from '@/bindings/DataTable';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { WorkbookSummary } from '@/bindings/WorkbookSummary';
import type { SheetCell } from '@/bindings/SheetCell';
import type { SheetLook } from '@/bindings/SheetLook';
import StudioHeader from '@/components/work/StudioHeader.vue';
import StatusBar from '@/components/work/StatusBar.vue';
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
// The name of the sheet in the file. A new name is only in the unsaved changes.
const opened = ref('');
const original = shallowRef<WorkbookSummary['sheets']>([]);
const sheetChanges = shallowRef<ReadonlyMap<string, readonly SheetStep[]>>(new Map());
const tabs = computed(() => sheetTabs(original.value, sheetChanges.value));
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
  sheet: () => opened.value,
  allowed: () => !!meta.value && !partial.value && !original.value.some((s) => s.hidden && s.name === opened.value),
  replaced: (file) => emit('replaced', file),
  refresh: async (data) => {
    if (!meta.value) return;
    ++version;
    ++windowId;
    ++readId;
    pendingView = pendingSelection = false;
    clearTimeout(timer);
    const colsChanged =
      (data.columns !== undefined &&
        (data.columns !== meta.value.columns ||
          (data.sourceColumns !== undefined && data.sourceColumns.join(',') !== meta.value.sourceColumns.join(',')))) ||
      (data.widths !== undefined && data.widths.join(',') !== meta.value.widths.join(','));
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
    await Promise.all([refreshCells(), showSelection()]);
    if (colsChanged && screen.value) {
      const sample = [...screen.value.rows.values()].map((r) => r.values);
      if (sample.length) fitted.value = fit(sample);
    }
  },
});
const { state, editable, locked, line, draft, changing, recovered, replace: replaceOriginal, copyLook, recoveryError } = editor;
watch(state, (now) => {
  if (now && opened.value) sheetChanges.value = new Map(sheetChanges.value).set(opened.value, now.steps ?? []);
});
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
  const local = detail.value?.style;
  if (!design || local?.reset) return { ...local };
  const style: Style = {
    bold: design.bold,
    italic: design.italic,
    underline: design.underline,
    strike: design.strike,
  };
  if (design.fill) style.fill = design.fill;
  if (design.colour) style.colour = design.colour;
  // A new workbook is shown in the font of the application until one is chosen.
  if (!fresh.value) {
    if (design.font) style.font = design.font;
    const size = points(design.size);
    if (size) style.size = size;
  }
  if (['left', 'center', 'right'].includes(design.align)) style.align = design.align as Style['align'];
  if (design.valign === 'top' || design.valign === 'center') style.valign = design.valign;
  return { ...style, ...local };
});
const fresh = computed(() => props.file.name === 'Untitled.xlsx');
async function format(style: Style) {
  await editor.format(style);
  grid.value?.focus();
}
const painting = ref(false);
function rememberLook() {
  // What the first cell does not have is said too, so the other cells lose it.
  copyLook.value = {
    bold: false,
    italic: false,
    underline: false,
    strike: false,
    fill: 'none',
    colour: 'auto',
    ...currentStyle.value,
  };
}
function paint() {
  if (painting.value) {
    painting.value = false;
    return;
  }
  rememberLook();
  painting.value = true;
  message.value = 'Select the cells to format. Press Escape to stop.';
  void nextTick(() => grid.value?.focus());
}
function painted() {
  if (!painting.value || !copyLook.value) return;
  painting.value = false;
  message.value = '';
  void format(copyLook.value);
}
function gridKey(e: KeyboardEvent) {
  const style = styleOf(e);
  if (painting.value && (e.key === 'Escape' || e.key === 'Enter')) {
    if (e.key === 'Enter') painted();
    else {
      painting.value = false;
      message.value = '';
    }
  } else if (style && formatting.value && !formatting.value.disabled) void format({ [style]: !currentStyle.value[style] });
  else return editor.key(e);
  e.preventDefault();
  e.stopPropagation();
}
/** Starts a formula that people can still change: below the selection, or for the numbers above one cell. */
async function insertFunction(name: string) {
  const { firstRow, firstColumn: c, lastRow, lastColumn } = range.value;
  let row = firstRow,
    from = firstRow,
    to = lastRow;
  if (firstRow === lastRow && c === lastColumn) {
    to = firstRow - 1;
    from = firstRow;
    while (from > 1 && looksNumeric(cell(from - 1, c).replace(/[,\s$€£¥]/g, ''))) from--;
  } else {
    row = lastRow + 1;
    while (screen.value?.rows.has(row) && cell(row, c)) row++;
    if (!screen.value?.rows.has(row)) {
      error.value = 'There is no empty cell in view below these cells. Select the cell for the result first.';
      return;
    }
  }
  const at = (r: number, column: number) => labels.value[column - 1]! + (rowLabel(r) || detail.value?.source || r);
  const text = '=' + name + '(' + (from <= to ? at(from, c) + ':' + at(to, lastColumn) + ')' : '');
  grid.value?.select(row, c);
  await nextTick();
  await editor.begin(text);
}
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
async function refreshCells() {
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
    if (id !== windowId && alive) void refreshCells();
  }
}
// Resizing while an edit is in flight must not read the previous revision.
let pendingView = false;
let pendingSelection = false;
watch(changing, (writing) => {
  if (writing || !alive) return;
  if (pendingView) void refreshCells();
  if (pendingSelection) void showSelection();
  pendingView = pendingSelection = false;
});
function viewport(rows: number[], columns: number[]) {
  want = { rows, columns };
  ++windowId;
  if (changing.value) pendingView = true;
  else if (!busy.value) void refreshCells();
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
  const local = screen.value?.rows.get(r)?.extra?.[c];
  const design = drawn(style && meta.value?.looks[style[1]], local);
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
  // A new workbook keeps the font of the application until one is chosen.
  const pixels = fresh.value && !local?.size ? undefined : design.pixels,
    font = fresh.value ? local?.font : design.font,
    align = fresh.value ? local?.align : design.align;
  return {
    textAlign:
      align === 'left' || align === 'right' || align === 'center'
        ? align
        : style?.[0] === 'number' || (r !== meta.value?.heading && looksNumeric(cell(r, c)))
          ? 'right'
          : 'left',
    fontSize: pixels ? Math.max(8, Math.min(128, Math.round((pixels * zoom.value) / 100))) + 'px' : undefined,
    fontFamily: font ? '"' + font.replace(/["\\]/g, '') + '", sans-serif' : undefined,
    whiteSpace: design.wrap ? 'pre-wrap' : undefined,
    boxShadow: design.border ? 'inset 0 0 0 1px currentColor' : undefined,
    textDecorationLine: design.line,
    alignContent: design.place,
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
  if (meta.value && !partial.value) positions.set(opened.value, snapshot());
  painting.value = false;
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
    if (!original.value.length) original.value = preview.book.sheets;
    opened.value = preview.name;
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
        void refreshCells();
        void showSelection();
      }
    }
  }
}
async function navigate(place: Place) {
  if (!place.cells) return;
  pending = place;
  if (!meta.value || busy.value) return;
  if (place.sheet && place.sheet !== opened.value && !/\.[ct]sv$/i.test(props.file.name)) return void open(place.sheet);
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
      void refreshCells();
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
async function copy(event?: Event) {
  event?.preventDefault();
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
const giveBack = shallowRef<InstanceType<typeof GiveBack>>();
const sendTo = shallowRef<InstanceType<typeof SendTo>>();
const addToNote = shallowRef<InstanceType<typeof AddToNote>>();
const layoutStart = ref('');
function showLayout(change = '') {
  layoutStart.value = change;
  panel.value = 'Layout';
}
async function newSpreadsheet() {
  try {
    openTool('data-studio', [(await call('runTool', { kind: 'sheet.new', handles: [], params: {} })) as OpenedFile]);
  } catch (e) {
    fail(e);
  }
}
function sortBy(desc: boolean) {
  // Numbers sort by size only when every value in view is one. Codes keep their order as text.
  const values = [...(screen.value?.rows.keys() ?? [])]
    .filter((r) => r > (meta.value?.heading ?? 0))
    .map((r) => cell(r, selected.value).trim())
    .filter(Boolean);
  numeric.value = !!values.length && values.every((v) => looksNumeric(v));
  order(desc);
}
const formatting = computed(() =>
  meta.value && !partial.value && editable.value
    ? {
        look: currentStyle.value,
        text: detail.value?.cell?.text ?? cell(range.value.firstRow, selected.value),
        disabled: locked.value || !!draft.value,
        apply: (style: Style) => void format(style),
        insert: (name: string) => void insertFunction(name),
      }
    : undefined,
);
const commands = computed<Handlers>(() => {
  const { r, c, lastR, lastC } = currentLayoutCoords();
  const ready = !partial.value && !!meta.value,
    still = locked.value || !!draft.value,
    fixed = still || !editable.value;
  const quick = (step: Record<string, unknown>, possible = true): Handler => ({
    run: () => void editor.layout(step),
    disabled: !canQuickLayout.value || !possible,
  });
  const small = (step: Record<string, unknown>, possible = true): Handler => ({
    ...quick(step, possible && !isStreaming.value),
    ...(isStreaming.value ? { note: 'smaller files only' } : {}),
  });
  const area = { firstRow: r, lastRow: lastR, firstColumn: c, lastColumn: lastC };
  const open = (name: string, disabled: boolean): Handler => ({ run: () => show(name), disabled, on: panel.value === name });
  const analysis = !ready || !meta.value?.columns || !!busy.value;
  return {
    new: { run: () => void newSpreadsheet() },
    open: { run: () => void pickAndOpen() },
    save: { run: showSave, disabled: locked.value || !ready },
    ...(excelFile.value && !fresh.value
      ? { replace: { run: () => (replaceOriginal.value = true), disabled: locked.value || !state.value?.changes } }
      : {}),
    export: { run: () => giveBack.value?.start(), disabled: still || !ready },
    sendTo: { run: () => sendTo.value?.start(), disabled: !sendTo.value },
    addToNote: { run: () => addToNote.value?.start(), disabled: !addToNote.value },
    csv: { run: save, disabled: locked.value || !ready },
    print: { run: openPrint, disabled: still || !ready },
    undo: { run: () => void editor.undo(), disabled: still || !state.value?.canUndo },
    redo: { run: () => void editor.undo(true), disabled: still || !state.value?.canRedo },
    edit: { run: () => void editor.begin(), disabled: fixed },
    copy: { run: () => void copy(), disabled: !ready },
    pasteFormulas: open('Paste formulas', fixed),
    fill: { run: () => void editor.fill(), disabled: fixed },
    series: { run: () => void editor.fill(true), disabled: fixed },
    clear: { run: () => void editor.clear(), disabled: fixed },
    find: open('Find', false),
    sortUp: { run: () => sortBy(false), disabled: analysis || still },
    sortDown: { run: () => sortBy(true), disabled: analysis || still },
    filter: open('Filter', !ready),
    ...(hasFilterOrSort.value ? { original: { run: () => apply([], []), disabled: !!busy.value } } : {}),
    ...(beforeDrill.value
      ? { back: { run: () => apply(beforeDrill.value!, sort.value, () => (panel.value = 'Summary')), disabled: !!busy.value } }
      : {}),
    clean: open('Clean', fixed),
    compare: open('Compare', locked.value || !ready),
    summary: open('Summary', analysis),
    chart: open('Chart', analysis),
    ...(editable.value
      ? {
          highlight: open('Highlight', fixed),
          copyLook: { run: rememberLook, disabled: fixed },
          pasteLook: { run: () => copyLook.value && void format(copyLook.value), disabled: fixed || !copyLook.value },
        }
      : {}),
    ...(excelFile.value && editable.value
      ? {
          layout: { run: () => showLayout(), disabled: fixed },
          freezeRow: quick({ op: 'freeze', rows: 1, columns: 0 }),
          freezeColumn: quick({ op: 'freeze', rows: 0, columns: 1 }),
          freezeHere: quick({
            op: 'freeze',
            rows: Math.max(0, range.value.firstRow - 1),
            columns: Math.max(0, range.value.firstColumn - 1),
          }),
          unfreeze: quick({ op: 'unfreeze' }),
          hideRow: quick({ op: 'hideRow', at: r }, !!r),
          unhideRows: quick({ op: 'unhideRow' }),
          hideColumn: small({ op: 'hideColumn', at: c }, !!c),
          unhideColumns: small({ op: 'unhideColumn' }),
          rowAbove: quick({ op: 'insertRow', at: r }, !!r),
          rowBelow: quick({ op: 'insertRow', at: lastR + 1 }, !!lastR),
          deleteRow: quick({ op: 'deleteRow', at: r }, !!r),
          columnLeft: small({ op: 'insertColumn', at: c }, !!c),
          columnRight: small({ op: 'insertColumn', at: lastC + 1 }, !!lastC),
          deleteColumn: small({ op: 'deleteColumn', at: c }, !!c),
          addSheet: { ...small({}), run: () => askName('addSheet') },
          choices: { run: () => showLayout('choiceList'), disabled: !canQuickLayout.value },
          colourRule: { run: () => showLayout('colourRule'), disabled: !canQuickLayout.value },
          merge: quick({ op: 'merge', ...area }, !!r && !!c && (r !== lastR || c !== lastC)),
          unmerge: quick({ op: 'unmerge', ...area }, !!r && !!c),
        }
      : {}),
  };
});
const menus = computed(() => sheetMenus(commands.value, formatting.value, { at: zoom.value, set: (n) => (zoom.value = n) }));
const contextMenu = computed(() => {
  const ids: CommandId[] = [
    'rowAbove',
    'rowBelow',
    'deleteRow',
    'hideRow',
    'unhideRows',
    'columnLeft',
    'columnRight',
    'deleteColumn',
    'hideColumn',
    'unhideColumns',
    'freezeHere',
    'unfreeze',
    'merge',
  ];
  return [
    ...ids.flatMap((id) => {
      const command = commands.value[id];
      return command && !command.disabled ? [{ label: nameOf(id), run: command.run }] : [];
    }),
    { label: 'Print selection', run: openPrint },
    { label: 'Filter this column', run: () => show('Filter') },
  ];
});

const naming = ref<{ op: 'addSheet' | 'copySheet' | 'renameSheet'; name: string }>();
const namings = {
  addSheet: { title: 'New sheet', button: 'Add sheet' },
  copySheet: { title: 'Duplicate this sheet', button: 'Duplicate' },
  renameSheet: { title: 'Rename this sheet', button: 'Rename' },
};
const activeTab = computed(() => tabs.value.find((t) => t.source === opened.value));
function askName(op: NonNullable<typeof naming.value>['op']) {
  const taken = tabs.value.map((t) => t.name),
    now = activeTab.value?.name ?? '';
  naming.value = { op, name: op === 'renameSheet' ? now : freeName(op === 'addSheet' ? 'Sheet' : now + ' copy', taken) };
}
async function nameSheet() {
  const chosen = naming.value;
  if (!chosen?.name.trim()) return;
  naming.value = undefined;
  if (!(await editor.layout({ op: chosen.op, name: chosen.name.trim() })) || error.value) return;
  if (chosen.op !== 'renameSheet') message.value = 'Sheet added. Save a copy and open it to work on the new sheet.';
}
const tabItems = computed<MenuEntry[]>(() => {
  const at = tabs.value.findIndex((t) => t.source === opened.value),
    shown = tabs.value.filter((t) => !t.hidden && !t.removed),
    disabled = !canQuickLayout.value || isStreaming.value || !!activeTab.value?.removed;
  const step = (op: string, more: Record<string, unknown> = {}) => void editor.layout({ op, ...more });
  const hidden = tabs.value.filter((t) => t.hidden && !t.removed);
  return [
    { label: 'Rename…', icon: 'pen', disabled, run: () => askName('renameSheet') },
    { label: 'Duplicate…', icon: 'copy', disabled, run: () => askName('copySheet') },
    { label: 'Move left', icon: 'left', disabled: disabled || at < 1, divide: true, run: () => step('moveSheet', { at }) },
    {
      label: 'Move right',
      icon: 'chevron',
      disabled: disabled || at >= tabs.value.length - 1,
      run: () => step('moveSheet', { at: at + 2 }),
    },
    { label: 'Hide sheet', icon: 'hide', disabled: disabled || shown.length < 2, divide: true, run: () => step('hideSheet') },
    ...(hidden.length
      ? [
          {
            label: 'Show hidden sheet',
            icon: 'table' as const,
            disabled,
            items: hidden.map((t) => ({ label: t.name, run: () => step('showSheet', { name: t.name }) })),
          },
        ]
      : []),
    {
      label: 'Delete sheet',
      icon: 'trash',
      disabled: disabled || shown.length < 2,
      divide: true,
      run: () => step('deleteSheet'),
    },
  ];
});
function openTab(tab: SheetTab) {
  if (!tab.source) message.value = 'This sheet is new. Save a copy and open it to work on it.';
  else if (tab.source !== opened.value) void open(tab.source);
}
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
  <section class="book" data-studio="sheet" @keydown="shortcut">
    <StudioHeader kind="sheet" :name="file.name" :state="partial ? 'Opening…' : editor.label.value" :menus="menus">
      <template #actions
        ><button v-if="linked" class="btn" @click="backToNote(file.handle)">Back to note</button
        ><button class="btn primary" :disabled="locked || partial" @click="showSave">
          <AppIcon name="save" :size="16" />Save a copy
        </button></template
      >
      <template #toolbar>
        <SheetToolbar :commands="commands" :formatting="formatting" :painting="painting" @paint="paint">
          <SendTo
            ref="sendTo"
            v-if="meta && address && !partial"
            :file="file"
            :sheet="opened"
            :cells="address"
            :rows="selectionRows"
            :can-link-table="!sort.length && !filters.length"
          />
          <AddToNote
            ref="addToNote"
            v-if="meta && address && !partial"
            :file="file"
            :sheet="opened"
            :cells="address"
            :can-link-table="!sort.length && !filters.length"
          />
          <GiveBack ref="giveBack" :file="file" :ask="ask" :selection="range" :disabled="partial || locked || !!draft" />
        </SheetToolbar>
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
          :key="opened"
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
          :class="{ painting }"
          @keydown="gridKey"
          @pointerup="painted"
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
        <HighlightCells
          v-else-if="panel === 'Highlight'"
          :address="address"
          :busy="locked || !!draft"
          @highlight="highlight"
          @close="closeTools"
        />
        <SheetLayout
          v-else-if="panel === 'Layout'"
          :key="layoutStart"
          :initial="layoutStart"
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
        <SidePanel v-else-if="panel" size="sheet" :title="panel" @close="closeTools">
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
      <StatusBar v-model:zoom="zoom" class="sheets">
        <template v-for="t of tabs" :key="(t.source ?? 'new') + t.name">
          <button
            :disabled="locked || !!draft"
            role="tab"
            :aria-label="t.name + (t.hidden ? ', Hidden' : '') + (t.removed ? ', Deleted' : '') + (t.source ? '' : ', New')"
            :aria-selected="t.source === opened"
            :aria-pressed="t.source === opened"
            class="btn quiet"
            :class="{ removed: t.removed }"
            @click="openTab(t)"
            @dblclick="t.source === opened && !tabItems[0]?.disabled && askName('renameSheet')"
          >
            {{ t.name }}{{ t.hidden ? ' · Hidden' : '' }}{{ t.source ? '' : ' · New' }}
          </button>
          <DropMenu
            v-if="excelFile && editable && t.source === opened"
            :label="'Options for ' + t.name"
            :disabled="locked || !!draft"
            :items="tabItems"
          />
        </template>
        <button
          v-if="commands.addSheet"
          class="btn quiet add"
          title="New sheet"
          aria-label="New sheet"
          :disabled="commands.addSheet.disabled"
          @click="commands.addSheet.run()"
        >
          <AppIcon name="plus" :size="16" />
        </button>
        <template #right>
          <span
            >{{ (meta.usedRows ?? Math.max(meta.rows - meta.heading, 0)).toLocaleString()
            }}{{ filters.length ? ' of ' + totalRows.toLocaleString() : '' }} rows</span
          ><template v-if="stats"
            ><span v-if="stats.sum != null"
              >Sum {{ stats.sum.toLocaleString() }} · Average {{ stats.average?.toLocaleString() }}</span
            ><span>Count {{ stats.count }}</span></template
          >
        </template>
      </StatusBar>
    </template>
    <ModalDialog v-if="recovered" title="Restore workbook edits?" @close="() => {}">
      <p>Restore the local recovery copy for {{ meta?.name }}? Your file has not changed.</p>
      <div class="row">
        <button class="btn primary" :disabled="locked" @click="editor.restore">Restore edits</button>
        <button class="btn" :disabled="locked" @click="editor.clearRecovery">Discard recovery copy</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="naming" :title="namings[naming.op].title" @close="naming = undefined">
      <form class="stack" @submit.prevent="nameSheet">
        <label>Sheet name<input v-model="naming.name" class="input" maxlength="31" required aria-label="Sheet name" /></label>
        <div class="row">
          <button type="button" class="btn" @click="naming = undefined">Cancel</button>
          <button class="btn primary">{{ namings[naming.op].button }}</button>
        </div>
      </form>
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
.area :deep(.work-grid) {
  border-radius: 0;
  flex: 1;
  min-width: 0;
}
.area :deep([role='gridcell']) {
  padding: 0;
}
.filter-heading {
  position: absolute;
  inset: 0 4px 0 auto;
  color: inherit;
}
.entry:has(.filter-heading) {
  padding-right: 20px;
}
.entry {
  position: relative;
  padding: 0 8px;
  height: 100%;
  align-content: center;
  display: block;
  width: 100%;
}
.painting :deep([role='gridcell']) {
  cursor: copy;
}
footer .removed {
  text-decoration: line-through;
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
.sheets :deep(button[aria-pressed='true']) {
  color: var(--accent);
  background: var(--light);
  box-shadow: inset 0 2px var(--accent);
  border-radius: 0;
}
.sheets {
  padding-left: var(--gap-2);
}
.sheets :deep(.facts) {
  gap: var(--gap-1);
  overflow-x: auto;
  scrollbar-width: thin;
}
/* Always in reach, also behind more sheets than fit. */
.sheets .add {
  position: sticky;
  right: 0;
  background: var(--panel);
}
.sheets :deep(.facts .btn) {
  flex: none;
  font-size: var(--text);
}
</style>
