<script setup lang="ts">
import { windowEditor, type State } from './windowEditor';
import { turnStyle, type StyleOf } from './borders';
import { contrast, drawn, fromFile, highlightRange, points, type Highlight } from './highlight';
import {
  gridCell,
  gridMenu,
  iconOf,
  numberItems,
  sheetMenus,
  styleOf,
  useGridTools,
  type CommandId,
  type Handler,
  type Handlers,
} from './commands';
import GridTools from './GridTools.vue';
import { freeName, sheetTabs, type SheetStep, type SheetTab } from './tabs';
import SheetToolbar from './SheetToolbar.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import type { MenuEntry } from '@/components/work/action';
import { block, typed, type Edit, type Style } from './edit';
import { boxes, isBox, toggled } from './ticks';
import TickBox from './TickBox.vue';
import SheetLayout from './SheetLayout.vue';
import WindowActions from './WindowActions.vue';
import type { WorkAction } from '@/components/work/action';
import { combo, label as keyLabel, useShortcuts } from '@/lib/shortcuts';
import GiveBack from './GiveBack.vue';
import { fit, numeric as looksNumeric, rememberSample } from './presentation';
import { openTool, pickAndOpen, settings } from '@/lib/store';
const fitted = ref<number[]>([]);
import HeadingRail from './HeadingRail.vue';
import { depth, groupAt, railOf, STEP, type Group } from './groups';
import FormulaHints from './FormulaHints.vue';
import { areasOf, explained } from './functions';
import RulesPanel from './RulesPanel.vue';
import ChecksPanel from './ChecksPanel.vue';
import NamesPanel from './NamesPanel.vue';
import TablePanel from './TablePanel.vue';
import TidyPanel from './TidyPanel.vue';
import PrintSheet from './PrintSheet.vue';
import PasteSpecial from './PasteSpecial.vue';
import { beneath, tint, type Area, type Aside, type Check, type Choice, type Page, type SheetTable, type Tone } from './aside';
import { EmptySheet, MOST, readPaper, type PaperSheet, type Scope, type Source } from './paper';
import { bare, formatOf, special, type Copied, type Part } from './special';
import { valueOf } from './tidy';
import HighlightCells from './HighlightCells.vue';
import CellExtra from './CellExtra.vue';
import ChartPanel from './ChartPanel.vue';
import SheetCharts from './SheetCharts.vue';
import SheetPictures from './SheetPictures.vue';
import PictureText from './PictureText.vue';
import { sheetPictures, type SheetPicture } from './pictures';
import NumberPanel from './NumberPanel.vue';
import type { Area as Cells, Found, asCells } from './bigNumber';
import type { ChartPlace, Look, SheetChart } from './figure';
import ModalDialog from '@/components/ModalDialog.vue';
import SendTo from '@/components/work/SendTo.vue';
import SheetRefresh from '@/components/linked/SheetRefresh.vue';
import { arrivals } from '@/lib/sendTo/route';
import { plural } from '@/lib/format';
import { starting } from './starting';
import { computed, nextTick, onBeforeUnmount, ref, shallowReactive, shallowRef, watch } from 'vue';
import type { DataTable } from '@/bindings/DataTable';
import { defaultImportOptions, type DataImportOptions } from '@/lib/data';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { WorkbookSummary } from '@/bindings/WorkbookSummary';
import type { SheetCell } from '@/bindings/SheetCell';
import type { SheetLook } from '@/bindings/SheetLook';
import StudioHeader from '@/components/work/StudioHeader.vue';
import StatusBar from '@/components/work/StatusBar.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import WorkGrid from '@/components/grid/WorkGrid.vue';
import AppIcon from '@/components/AppIcon.vue';
import { usePlace, backToNote } from '@/notes/jump';
import type { Place } from '@/notes/links/place';
import { columnName, gridText, type Spot } from '@/components/grid/grid';
import { copyText } from '@/lib/clipboard';
import { asError, call } from '@/lib/bridge';
import { readFailure, reason } from './read';
import { savedScope, type SavedRows } from './savedScope';
import { workbookNotices } from './save';
import SummaryPanel from './SummaryPanel.vue';
import AuditPanel from './AuditPanel.vue';
import TracePanel from './TracePanel.vue';
import { precedents, type ReadInputs, type UsesPage } from './trace';
import type { AskAudit, AuditPage } from './audit';
import EarlierPanel from './EarlierPanel.vue';
import { earlierWorkbook } from './earlier';
import { checkCopy } from './copyCheck';
import { leftOut } from './leftOut';
import SavedCopy, { type CopyReport } from '@/components/SavedCopy.vue';
import type { Config, Detail, Aggregate } from './summary';
import SavedViews from './SavedViews.vue';
import { useKept } from './kept';
import FileSettings from './FileSettings.vue';
import { isUsual, kept as asKept, readNumbers, showCell, sample, showNumber, written, type Numbers } from './numbers';
import SlicerStrip from './SlicerStrip.vue';
import { MOST_SLICERS, type Slicer } from './slicers';
import { columnsAfter, ROOM, rowsAfter } from './room';
import { said, type Filter, type Sort, type WrittenView } from './views';

interface Meta {
  state?: State;
  name: string;
  rows: number;
  savedHeading: number;
  hiddenColumns: number;
  usedRows?: number;
  columns: number;
  heading: number;
  widths: number[];
  looks: SheetLook[];
  frozen: number;
  frozenRows?: number;
  aside?: Aside | null;
  notices: string[];
  sourceColumns: number[];
  headings?: string[];
  book: WorkbookSummary;
}
interface Row {
  row: number;
  source: number;
  values: string[];
  styles: [string, number, boolean?][];
  extra?: Record<number, Style>;
  /** The columns with a comment. */
  notes?: number[];
  /** The colours that rules give to the columns. */
  tones?: Record<number, Tone>;
  /** The colours of a table, which lie under those of the cell. */
  under?: Record<number, Tone>;
  /** The kind, the value and the formula of each cell, when they were asked for. */
  cells?: [string, string, string | null][];
}
type Data = { data: Row[]; charts?: SheetChart[]; pictures?: SheetPicture[]; morePictures?: number };
const props = defineProps<{ id?: string; embedded?: boolean; file: OpenedFile }>();
const emit = defineEmits<{
  replaced: [file: OpenedFile];
  compare: [data?: DataTable, right?: { file: OpenedFile; table: DataTable }];
  /** Asks for the screen on which the separator, encoding and dates of a text file can be chosen. */
  read: [sheet: string, options: DataImportOptions];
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
  value.value = written(filters.value.find((f) => f.col === column)?.value ?? '', numbers.value);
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
const kept = useKept(props.file),
  views = shallowRef<InstanceType<typeof SavedViews>>(),
  numbers = computed(() => readNumbers(kept.data.value.numbers));
/** The slicers of each sheet. They belong to the screen and not to the file. */
const slicers = ref<Record<string, Slicer[]>>({}),
  strip = shallowRef<InstanceType<typeof SlicerStrip>>();
function addSlicer() {
  const col = meta.value?.sourceColumns[selected.value - 1],
    here = slicers.value[opened.value] ?? [];
  if (!col || here.some((s) => s.col === col)) return;
  if (here.length >= MOST_SLICERS) error.value = `A sheet has up to ${MOST_SLICERS} slicers. Close one first.`;
  else slicers.value[opened.value] = [...here, { col, name: headings.value[selected.value - 1]! }];
}
interface Seen {
  source: number;
  cell: SheetCell;
  style?: Style;
  comment?: string | null;
  link?: string | null;
  check?: Check | null;
  /** Whether a protected sheet lets this cell change. */
  open?: boolean;
  /** Whether it was left open for that. */
  loose?: boolean;
  /** Why a formula without a saved result could not be calculated. */
  empty?: string | null;
  /** Whether the result was calculated on opening, because the file has none. */
  made?: boolean;
}
const detail = shallowRef<Seen>(),
  stats = shallowRef<{ count: number; sum: number | null; average: number | null }>();
const config = shallowRef<Config>();
const beforeDrill = shallowRef<Filter[]>();
const headings = computed(() => labels.value.map((letter, i) => meta.value?.headings?.[i] || 'Column ' + letter));
const totalRows = ref(0);
const selected = computed(() => range.value.firstColumn);
const labels = computed(() => meta.value?.sourceColumns.map(columnName) ?? []);
/** How far the person went past the data. The empty rows and columns reach at least that far. */
const asked = ref({ rows: 0, columns: 0 });
const typable = computed(() => (editable.value && !partial.value ? state.value?.after : undefined) ?? undefined);
const room = computed(() => {
  const { rows = 0, columns = 0 } = meta.value ?? {},
    after = typable.value;
  return {
    rows: after && !hasFilterOrSort.value ? rowsAfter(after, Math.max(ROOM.rows, asked.value.rows - rows)) : 0,
    columns: after ? columnsAfter(after, Math.max(ROOM.columns, asked.value.columns - columns)) : [],
  };
});
/** Every column that is shown, also the empty ones after the data. */
const shownColumns = computed(() => [...(meta.value?.sourceColumns ?? []), ...room.value.columns]);
const letters = computed(() => shownColumns.value.map(columnName));
/** The letters of every column that can be reached, for an address that was typed. */
const reachable = computed(() => [...labels.value, ...(typable.value ? columnsAfter(typable.value).map(columnName) : [])]);
/** Shows the empty rows and columns until this cell. */
async function reach(row: number, column: number) {
  asked.value = { rows: Math.max(asked.value.rows, row), columns: Math.max(asked.value.columns, column) };
  await nextTick();
}
const sortHere = computed(() => sort.value.find((s) => s.col === selected.value));
watch([selected, sort], () => (numeric.value = sortHere.value?.number ?? false));
const sortOrder = computed(() =>
  sort.value.map(({ col, desc, number }) => {
    const mode = number == null ? 'automatic' : number ? 'numbers' : 'text';
    return `${labels.value[col - 1]} · ${headings.value[col - 1]} ${desc ? 'descending' : 'ascending'} (${mode})`;
  }),
);
const viewSummary = computed(() =>
  [
    ...(sortOrder.value.length ? [`Sorted by ${sortOrder.value.join(', then ')}`] : []),
    ...filters.value.map((f) => `${labels.value[f.col - 1]} · ${headings.value[f.col - 1]} ${said(f)}`),
  ].join(' · '),
);
// The name of the sheet in the file. A new name is only in the unsaved changes.
const opened = ref('');
const original = shallowRef<WorkbookSummary['sheets']>([]);
const sheetChanges = shallowRef<ReadonlyMap<string, readonly SheetStep[]>>(new Map());
const tabs = computed(() => sheetTabs(original.value, sheetChanges.value));
/** Panels in which one change often follows another. */
const staying = ['Refresh data', 'Colour rules', 'Checks', 'Names', 'Table', 'Earlier workbook'];
// Rows that were sent to this sheet are compared here first.
watch(
  () => props.id && arrivals.get(props.id),
  (there) => there && (panel.value = 'Refresh data'),
  { immediate: true },
);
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
  numbers: () => numbers.value,
  filtered: () => hasFilterOrSort.value,
  allowed: () => !!meta.value && !partial.value && !original.value.some((s) => s.hidden && s.name === opened.value),
  replaced: (file) => emit('replaced', file),
  copied: (file) => (copyMade.value = file),
  reopen: async (name) => {
    // The names in the working copy are the new ones, and it has no changes of its own yet.
    const here = name === opened.value ? snapshot() : undefined,
      beside = panel.value;
    positions.clear();
    // A change of this sheet itself leaves the person where they were.
    if (here) positions.set(name, here);
    sheetChanges.value = new Map();
    original.value = [];
    await present(name);
    if (here && staying.includes(beside)) panel.value = beside;
    if (settings.keepUnsaved) void editor.checkpoint();
  },
  refresh: async (data) => {
    if (!meta.value) return;
    ++version;
    ++windowId;
    ++readId;
    pendingView = pendingSelection = false;
    clearTimeout(timer);
    // A filter goes with its column.
    const gone = (rule: { col: number }) => data.columns !== undefined && rule.col > data.columns;
    if (filters.value.some(gone)) filters.value = filters.value.filter((f) => !gone(f));
    if (sort.value.some(gone)) sort.value = sort.value.filter((s) => !gone(s));
    // A column that only came at the end, or went there, leaves the others as they are.
    const differs = (next?: number[], now: number[] = []) => !!next && next.some((n, i) => i < now.length && n !== now[i]);
    const colsChanged =
      differs(data.sourceColumns, meta.value.sourceColumns) ||
      differs(data.widths, meta.value.widths) ||
      (!data.sourceColumns && data.columns !== undefined && data.columns !== meta.value.columns);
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
      ...(data.aside !== undefined ? { aside: data.aside } : {}),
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
const frozen = computed(() => ({
  rows: pinned.value?.rows ?? meta.value?.frozenRows ?? 0,
  columns: pinned.value?.columns ?? meta.value?.frozen ?? 0,
}));
const excelFile = computed(() => /\.xls[xm]$/i.test(props.file.name));
const isStreaming = computed(
  () => !!state.value?.large || (meta.value?.rows ?? 0) > 50000 || props.file.bytes > 32 * 1024 * 1024,
);
const hasFilterOrSort = computed(() => !!(filters.value.length || sort.value.length));
const canQuickLayout = computed(
  () => excelFile.value && editable.value && !locked.value && !draft.value && !hasFilterOrSort.value,
);
/** The last selected row as the file counts it. It is often out of view, where no rows are loaded. */
const lastSource = ref(0);
/** The row of the file at an end of the selection, or 0 until it is known. A command waits for it and never guesses. */
function endOf(row: number) {
  const { firstRow, lastRow } = range.value;
  return Number(rowLabel(row)) || (row === firstRow && detail.value?.source) || (row === lastRow && lastSource.value) || 0;
}
const unread = 'The selected rows are still being read. Try again in a moment.';
function currentLayoutCoords() {
  const r = endOf(range.value.firstRow);
  const c = shownColumns.value[range.value.firstColumn - 1] ?? 0;
  const lastR = endOf(range.value.lastRow);
  const lastC = shownColumns.value[range.value.lastColumn - 1] ?? c;
  return { r, c, lastR, lastC };
}
/** The groups are drawn where the rows are in the order of the file. */
const groups = computed(() => (hasFilterOrSort.value ? undefined : meta.value?.aside?.groups));
const railWidth = computed(() => depth(groups.value?.rows ?? []) * STEP);
function rowRail(row: number) {
  const g = groups.value,
    at = Number(rowLabel(row));
  if (!g || !at) return;
  // A row above that is not loaded yet can't have hidden rows after it that would need a button here.
  const previous = row > 1 ? Number(rowLabel(row - 1)) || at - 1 : 0;
  return railOf(g.rows, g.before[0], at, previous, row < meta.value!.rows + room.value.rows ? at + 1 : undefined);
}
function columnRail(column: number) {
  const g = groups.value,
    all = shownColumns.value;
  const at = all[column - 1];
  if (g?.columns.length && at) return railOf(g.columns, g.before[1], at, all[column - 2] ?? 0, all[column]);
}
const foldGroup = (rows: boolean, { first, last, folded }: Group) =>
  void editor.layout({ op: 'fold', rows, first, last, closed: !folded });
const currentStyle = computed<Style>(() => styleOfCell(detail.value?.cell?.look, detail.value?.style));
function styleOfCell(look: number | undefined, local?: Style): Style {
  const design = meta.value?.looks[look ?? -1];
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
  Object.assign(style, fromFile(design));
  return { ...style, ...local };
}
const fresh = computed(() => props.file.name === 'Untitled.xlsx');
const rowWords = computed(() => {
  if (!meta.value) return '';
  const shown = meta.value.usedRows ?? Math.max(meta.value.rows - meta.value.heading, 0);
  return filters.value.length ? `${shown.toLocaleString()} of ${plural(totalRows.value, 'row')}` : plural(shown, 'row');
});
async function format(style: StyleOf) {
  await editor.format(style);
  grid.value?.focus();
}
const painting = ref(false);
function rememberLook() {
  copyLook.value = { ...bare, ...currentStyle.value };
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
const { tool, tools, goKey } = useGridTools();
function gridKey(e: KeyboardEvent) {
  if (goKey(e, commands.value)) return;
  const style = styleOf(e);
  if (painting.value && (e.key === 'Escape' || e.key === 'Enter')) {
    if (e.key === 'Enter') painted();
    else {
      painting.value = false;
      message.value = '';
    }
  } else if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'k' && commands.value.link) {
    if (!commands.value.link.disabled) askExtra('link');
  } else if (e.shiftKey && e.key === 'F2' && commands.value.comment) {
    if (!commands.value.comment.disabled) askExtra('comment');
  } else if (e.key === ' ' && !e.ctrlKey && !e.metaKey && !e.shiftKey && !e.altKey && !e.isComposing && canTick.value)
    void tick();
  else if (e.altKey && e.shiftKey && e.key.startsWith('Arrow')) {
    // Whole columns are meant when all rows are selected.
    const lines = range.value.lastRow - range.value.firstRow + 1 >= (meta.value?.rows ?? 0) ? 'Columns' : 'Rows';
    const act = { ArrowRight: 'group', ArrowLeft: 'ungroup', ArrowUp: 'fold', ArrowDown: 'fold' }[e.key] ?? 'fold';
    const command = commands.value[`${act}${lines}` as CommandId];
    if (command && !command.disabled) command.run();
    e.preventDefault();
  } else if (e.altKey && e.key === 'ArrowDown' && dropdown.value?.length && !draft.value)
    (e.target as HTMLElement).querySelector<HTMLElement>('.choose')?.click();
  else if (style && formatting.value && !formatting.value.disabled) void format({ [style]: !currentStyle.value[style] });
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
  if (from <= to && !(endOf(from) && endOf(to))) {
    error.value = unread;
    return;
  }
  const at = (r: number, column: number) => letters.value[column - 1]! + endOf(r);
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
const charts = shallowRef<SheetChart[]>([]),
  chosen = ref<number>(),
  layer = shallowRef<InstanceType<typeof SheetCharts>>();
let chartsOf = '';
const pictures = sheetPictures({
  ask,
  editor,
  grid,
  message,
  error,
  cell: currentLayoutCoords,
});
const { chosen: chosenPicture, describing } = pictures;
const heldPicture = ref<{ id: number; dx: number; dy: number; grow: number }>();
const floats = computed(() => [
  ...charts.value.map(({ row, column, place }) => ({ ...place, row, column })),
  ...pictures.ends.value,
]);
const chart = computed(() => charts.value.find((c) => c.id === chosen.value));
async function insertChart() {
  let made: { id: number; place: ChartPlace; look: Look } | undefined;
  const done = await editor.run(
    async () => {
      const reply = await ask<{ suggested: typeof made }>('window', { rows: [], columns: [], suggest: range.value });
      made = reply?.suggested;
      if (made) await editor.update('change', { operation: 'layout', step: { op: 'chart', ...made } });
    },
    false,
    true,
  );
  if (!done || !made) return;
  editChart(made.id);
  await nextTick();
  const at = chart.value;
  if (at) grid.value?.bring(at.row, at.column, at.place.width, at.place.height);
}
/** Why a large number can't become cells of this sheet. */
const noNumber = computed(() => {
  if (!excelFile.value) return 'Only an Excel file can hold it. Here it stays on the screen.';
  if (isStreaming.value) return 'This works in smaller Excel files only. Here it stays on the screen.';
  if (!editable.value) return 'This sheet can only be read.';
  return hasFilterOrSort.value ? 'Show all rows in their original order first.' : '';
});
/** The cells go in like pasted ones, so the sheet can get larger. Their look follows as a second step. */
async function putNumber([row, column]: [number, number], { text, looks }: ReturnType<typeof asCells>) {
  const name = columnName(column) + row,
    at = async () => ({
      row: (await ask<{ row: number | null }>('position', { source: row }))?.row || row,
      column: (meta.value?.sourceColumns.indexOf(column) ?? -1) + 1 || column,
    });
  const done = await editor.run(async () => {
    await editor.update('change', { operation: 'paste', ...(await at()), text: block(text), formulas: true });
    const place = await at();
    await editor.change(looks.map((l) => ({ ...l, row: place.row + l.row, column: place.column + l.column })));
    grid.value?.select(place.row + 1, place.column);
  });
  if (!done) return;
  panel.value = '';
  message.value = `The number is at ${name}. It follows its cells.`;
  grid.value?.focus();
}
async function placeChart(c: SheetChart, spot: Spot, width: number, height: number) {
  // Past the last row or column the numbers simply go on.
  const near = Math.max(0, ...[...(screen.value?.rows.keys() ?? [])].filter((r) => r <= spot.row)),
    row = near ? Number(rowLabel(near)) + spot.row - near : 0,
    list = meta.value?.sourceColumns ?? [],
    column = list[spot.column - 1] ?? (list.at(-1) ?? 0) + spot.column - list.length;
  const place = { row, column, x: spot.x, y: spot.y, width, height };
  if (row && column) await editor.layout({ op: 'chart', id: c.id, place });
  // A place that was refused goes back to the one before.
  layer.value?.settled();
}
async function removeChart(id: number) {
  if (panel.value === 'Chart settings') panel.value = '';
  await editor.layout({ op: 'chart', id });
  chosen.value = undefined;
  grid.value?.focus();
}
function editChart(id: number) {
  chosen.value = id;
  panel.value = 'Chart settings';
}
let pending: (Place & { tool?: string }) | undefined;
let timer: ReturnType<typeof setTimeout>;
function fail(e: unknown) {
  error.value = readFailure(e);
}
async function ask<T>(name: string, params: Record<string, unknown> = {}, saveGrant?: string, others: string[] = []) {
  const now = version,
    known = state.value?.revision;
  const v = (await call('runTool', {
    kind: 'table.' + name,
    handles: [props.file.handle, ...others],
    params: {
      sheet: sheet.value,
      query: { filters: filters.value, sort: sort.value },
      version,
      preview: partial.value,
      revision: known,
      ...params,
    },
    saveGrant,
  }).catch((e: unknown) => {
    const failure = asError(e);
    if (alive && 'detail' in failure && failure.detail.startsWith('The workbook session changed')) {
      // An edit that overtook a question makes its answer useless, nothing more. The edits are still there.
      // Pictures are read one after another while the sheet is in use, so an edit can overtake them too.
      const reads = ['window', 'cell', 'position', 'selection', 'draft', 'picture', 'find'].includes(name) || !!params.audit;
      if (reads && (changing.value || known !== state.value?.revision)) return void readAgain();
      void editor.lost();
    }
    throw e;
  })) as (T & { version: number }) | undefined;
  if (alive && v?.version === now && version === now) return v;
}
function readAgain() {
  if (changing.value) pendingView = pendingSelection = true;
  else {
    ++windowId;
    void refreshCells();
    void showSelection();
  }
}
function store(data: Data, cols: number[]) {
  // Grow only from windows already on screen. The grid retains manual overrides.
  if (data.data.length && data.data[0]?.row === 1) {
    const sample = fit(data.data.slice(0, 48).map((r) => r.values));
    for (const [i, c] of cols.entries()) {
      if (meta.value && c > meta.value.columns) break;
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
    // The rows of a filter can be fewer than those that were on the screen until now.
    const past = meta.value.rows + room.value.rows,
      rows = want.rows.filter((r) => !(r > past)),
      columns = want.columns.filter((c) => c <= shownColumns.value.length);
    if (!rows.length || !columns.length) return;
    // The numbers of the charts change only with the sheet, not while it is scrolled.
    const now = excelFile.value && !partial.value ? [opened.value, state.value?.revision].join() : '';
    const result = await ask<Data>('window', { rows, columns, ...(now && now !== chartsOf ? { charts: true } : {}) });
    if (result?.charts && now) {
      chartsOf = now;
      charts.value = result.charts;
      layer.value?.settled();
      pictures.take(result);
    }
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
/** A cell as it is shown, with the numbers and dates in the form of this file. */
function shown(r: number, c: number) {
  const i = screen.value?.index.get(c);
  return showCell(cell(r, c), i == null ? undefined : screen.value?.rows.get(r)?.styles[i]?.[0], numbers.value);
}
function layoutRule(op: string, r: number, c: number) {
  const row = Number(rowLabel(r)),
    column = shownColumns.value[c - 1];
  if (!column || !row) return;
  // The newest one counts.
  return state.value?.steps?.findLast(
    (s) =>
      s.op === op &&
      row >= (s.firstRow ?? 0) &&
      row <= (s.lastRow ?? 0) &&
      column >= (s.firstColumn ?? 0) &&
      column <= (s.lastColumn ?? 0),
  );
}
const dropdown = computed<Choice[] | null | undefined>(
  () =>
    layoutRule('choiceList', range.value.firstRow, range.value.firstColumn)?.values?.map((text) => ({ text })) ??
    detail.value?.check?.choices,
);
/** The place of the value that the cell has now. */
const chosenItem = computed(() => {
  const now = detail.value?.cell;
  const at = dropdown.value?.findIndex((c) => (c.kind === now?.kind && c.value === now?.raw) || c.text === now?.text) ?? -1;
  return at < 0 || !now?.raw ? '' : at;
});
function chooseItem(item: Choice | undefined) {
  if (!item) return;
  const value = item.kind ? valueOf(item.kind, item.value ?? '') : typed(item.text, false);
  void editor.run(() => editor.change([{ row: range.value.firstRow, column: range.value.firstColumn, ...value }]));
}
const values = ref<InstanceType<typeof ContextMenu>>();
/** Opens the values of the selected cell below it. */
function openValues(event: MouseEvent) {
  const entries = (dropdown.value ?? []).map((item, at) => ({
    label: item.text,
    checked: at === chosenItem.value,
    ...(item.fill
      ? { look: `background: ${item.fill}; color: ${contrast(item.fill)}; padding: 1px 10px; border-radius: 999px` }
      : {}),
    // The list of the cell may be read again while this one is open.
    run: () => chooseItem(item),
  }));
  // The same value from two cells is one choice.
  const seen = new Set<string>();
  void values.value?.show(
    event,
    entries.filter((e) => !seen.has(e.label) && seen.add(e.label)),
  );
}
function unverified(r: number, c: number) {
  const i = screen.value?.index.get(c);
  return i != null && screen.value?.rows.get(r)?.styles[i]?.[2];
}
function turnOf(r: number, c: number) {
  const row = screen.value?.rows.get(r),
    i = screen.value?.index.get(c);
  const local = row?.extra?.[c];
  return turnStyle(local?.turn ?? (local?.reset || i == null ? 0 : meta.value?.looks[row?.styles[i]?.[1] ?? -1]?.turn));
}
/** Whether the box of a cell is ticked. Nothing for a cell without one. */
function tickAt(r: number, c: number): boolean | undefined {
  const row = screen.value?.rows.get(r),
    i = screen.value?.index.get(c);
  if (!row || i == null || row.styles[i]?.[0] !== 'boolean' || !isBox(meta.value?.looks ?? [], row, i, c)) return;
  return row.values[i] === 'TRUE';
}
/** Reads the selected cells with their values and changes them as tick boxes. */
async function onBoxes(change: (looks: SheetLook[], area: { firstRow: number; columns: number[] }, rows: Row[]) => Edit[]) {
  await editor.run(async () => {
    const { firstRow, firstColumn, lastRow, lastColumn } = range.value;
    const columns = sequence(firstColumn, lastColumn - firstColumn + 1),
      count = lastRow - firstRow + 1;
    if (columns.length > 256 || count * columns.length > 10000) throw Error('Choose up to 10,000 cells.');
    const rows: Row[] = [],
      size = Math.min(256, Math.floor(8192 / columns.length));
    for (let i = 0; i < count; i += size) {
      const list = sequence(firstRow + i, Math.min(size, count - i));
      const block = await ask<Data>('window', { copy: true, full: true, rows: list, columns });
      if (block?.data.length !== list.length) throw Error('The cells changed meanwhile. Try again.');
      rows.push(...block.data);
    }
    const edits = change(meta.value!.looks, { firstRow, columns }, rows);
    if (edits.length) await editor.change(edits);
  });
}
const tick = () => onBoxes(toggled);
const canTick = computed(
  () => !!formatting.value && !formatting.value.disabled && tickAt(range.value.firstRow, range.value.firstColumn) !== undefined,
);
async function makeBoxes() {
  let said = '';
  await onBoxes((...of) => {
    const { edits, others } = boxes(...of);
    if (others) said = 'Cells with other values keep them. A box appears once a cell is TRUE or FALSE.';
    return edits;
  });
  if (said && !error.value) message.value = said;
  grid.value?.focus();
}
function look(r: number, c: number) {
  const i = screen.value?.index.get(c);
  const style = i == null ? undefined : screen.value?.rows.get(r)?.styles[i];
  const row = screen.value?.rows.get(r),
    local = row?.extra?.[c];
  const own = beneath(drawn(style && meta.value?.looks[style[1]], local), row?.under?.[c], local?.colour);
  const design = tint(own, row?.tones?.[c]);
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
    // An empty cell of a workbook has the look of a text. A number that is typed in it stands on the right like the others.
    typedNumber = excelFile.value && style?.[0] === 'number' && style[1] === 0,
    align = fresh.value || typedNumber ? local?.align : design.align;
  return {
    textAlign:
      align === 'left' || align === 'right' || align === 'center'
        ? align
        : style?.[0] === 'number' || (r !== meta.value?.heading && looksNumeric(cell(r, c)))
          ? 'right'
          : tickAt(r, c) === undefined
            ? 'left'
            : 'center',
    fontSize: pixels ? Math.max(8, Math.min(128, Math.round((pixels * zoom.value) / 100))) + 'px' : undefined,
    fontFamily: font ? '"' + font.replace(/["\\]/g, '') + '", sans-serif' : undefined,
    whiteSpace: design.wrap ? 'pre-wrap' : undefined,
    ...design.images,
    textDecorationLine: design.line,
    alignContent: design.place,
    fontWeight: design?.bold || r === meta.value?.heading ? 600 : 400,
    fontStyle: design?.italic ? 'italic' : 'normal',
    backgroundColor: design?.fill ?? undefined,
    color: design?.colour ?? (design?.fill ? '#1b263b' : undefined),
    boxShadow: marked(r, c),
  } as const;
}
const address = computed(() => {
  const { firstRow: r, firstColumn: c, lastRow: rr, lastColumn: cc } = range.value;
  const a = endOf(r),
    b = endOf(rr);
  if (!a || !b) return '';
  const start = letters.value[c - 1]! + a;
  return r === rr && c === cc ? start : start + ':' + letters.value[cc - 1] + b;
});
const formula = computed(() =>
  detail.value?.cell?.formula
    ? '=' + detail.value.cell.formula.replace(/^=/, '')
    : detail.value?.cell
      ? showCell(detail.value.cell.text, detail.value.cell.kind, numbers.value)
      : shown(range.value.firstRow, selected.value),
);
const trace = computed(() => {
  if (panel.value === 'Trace formula' && detail.value?.cell?.formula && activeTab.value)
    return precedents(formula.value, activeTab.value.name, tabs.value);
});
/** Mark only the direct references we can also identify in the panel. */
const named = computed(() => {
  if (draft.value) return areasOf(draft.value.text, meta.value?.name ?? '');
  return trace.value ? areasOf(formula.value, activeTab.value!.name) : [];
});
function marked(r: number, c: number): string | undefined {
  if (!named.value.length) return;
  const row = Number(rowLabel(r)),
    column = shownColumns.value[c - 1];
  if (!row || !column) return;
  const hit = named.value.find(({ area: [a, b, d, e] }) => row >= a && row <= d && column >= b && column <= e);
  if (!hit) return;
  const [a, b, d, e] = hit.area,
    ink = `var(--ref-${hit.colour})`;
  // One line around the whole range, and a light shade inside.
  const edges = [row === a && `inset 0 2px ${ink}`, row === d && `inset 0 -2px ${ink}`];
  edges.push(column === b && `inset 2px 0 ${ink}`, column === e && `inset -2px 0 ${ink}`);
  return [...edges, `inset 0 0 0 99px color-mix(in srgb, ${ink} 14%, transparent)`].filter(Boolean).join(', ');
}
const trouble = computed(() => (draft.value ? undefined : explained(detail.value?.cell?.text ?? '')));
const lines = computed(() => formula.value.split(/\r\n?|\n/, 3).length);
const earlier = 'This may be an earlier result. Choose Calculate now in the Data menu.';
const madeBefore = 'This was calculated before the last change, and the file has no result. Check it in Excel.';
/** Why the way of calculating can't be changed here. */
const noMode = computed(() => {
  if (!excelFile.value) return 'Only an Excel file keeps how it is calculated. Formulas here are always calculated.';
  if (isStreaming.value) return 'This can be changed in smaller Excel files only.';
  return editable.value ? '' : 'This sheet can only be read.';
});
const noResult = computed(() => {
  const cell = detail.value?.cell;
  return cell?.formula != null && !cell.text && cell.doubtful;
});
const fileNotices = computed(() => workbookNotices(meta.value?.book.notices, meta.value?.notices));
const notices = computed(() => {
  const own = pictures.note.value ? [pictures.note.value] : [];
  return [...new Set([...fileNotices.value.other, ...own])].join(' ');
});
async function showSelection() {
  // An immediate read supersedes the delayed one, which would hide the cell's list again.
  clearTimeout(timer);
  detail.value = undefined;
  stats.value = undefined;
  lastSource.value = 0;
  const token = ++readId;
  if (!meta.value || !(meta.value.rows || room.value.rows) || busy.value) return;
  const a = range.value;
  try {
    const info = await ask<Seen>('cell', {
      row: a.firstRow,
      column: a.firstColumn,
    });
    if (token !== readId || !info) return;
    detail.value = info;
    if (a.firstRow !== a.lastRow) {
      const end = await ask<Data>('window', { rows: [a.lastRow], columns: [a.firstColumn] });
      if (token !== readId) return;
      lastSource.value = end?.data[0]?.source ?? 0;
    }
    if (a.firstRow !== a.lastRow || a.firstColumn !== a.lastColumn) {
      const result = await ask<NonNullable<typeof stats.value>>('selection', { range: a });
      if (token === readId) stats.value = result;
    }
  } catch (e) {
    if (token === readId && alive) fail(e);
  }
}
watch(range, ({ lastRow, lastColumn }) => {
  const { rows, columns } = room.value;
  // The end of the empty rows moves on when somebody gets there.
  if (rows && lastRow >= meta.value!.rows + rows) asked.value = { ...asked.value, rows: lastRow + ROOM.rows };
  if (columns.length && lastColumn >= shownColumns.value.length)
    asked.value = { ...asked.value, columns: lastColumn + ROOM.columns };
  detail.value = undefined;
  stats.value = undefined;
  lastSource.value = 0;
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
  await present(name);
}
/** Until the sheet takes keys. It shows its rows earlier, while a recovery copy is still looked for. */
const opening = ref(true);
async function present(name: string) {
  opening.value = true;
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
  charts.value = [];
  pictures.reset();
  chosen.value = undefined;
  chartsOf = '';
  panel.value = '';
  filters.value = [];
  sort.value = [];
  range.value = { firstRow: 1, lastRow: 1, firstColumn: 1, lastColumn: 1 };
  asked.value = { rows: 0, columns: 0 };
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
    // Nothing is typed before it is known how numbers are read here.
    await kept.ready;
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
      opening.value = false;
      await nextTick();
      const begin = partial.value ? undefined : starting.get(props.file.handle);
      if (begin) {
        starting.delete(props.file.handle);
        await editor.putParts(begin.cells, begin.read);
      }
      if (meta.value) {
        if (pending && !partial.value) void navigate(pending);
        void refreshCells();
        void showSelection();
      }
    }
  }
}
const position = async (source: number) => (await ask<{ row: number | null }>('position', { source }))?.row;
/** Goes to a place, and then opens the panel of a tool when one is named. */
async function navigate(place: Place & { tool?: string }) {
  if (!place.cells) return;
  pending = place;
  if (!meta.value || busy.value) return;
  if (place.sheet && place.sheet !== opened.value && !/\.[ct]sv$/i.test(props.file.name)) return void open(place.sheet);
  pending = undefined;
  const at = async (address: string) => {
    const target = gridCell(address, reachable.value);
    if (!target?.column) return;
    const row = await position(target.source);
    if (!row) return;
    await reach(row, target.column);
    return [row, target.column] as const;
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
    if (place.tool) panel.value = place.tool;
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
  // What is being typed belongs to the row it began in. Another order would give that place to another record.
  if (draft.value) {
    message.value = 'Finish the current cell first.';
    return;
  }
  if ([...next, ...ordering].some((rule) => rule.col > (meta.value?.columns ?? 0))) {
    message.value = 'This column is empty. Select one with data first.';
    return;
  }
  void action('Applying view…', async () => {
    ++version;
    const data = await ask<{ rows: number; usedRows?: number; heading: number }>('view', {
      query: { filters: next, sort: ordering },
    });
    if (!data || !meta.value) return;
    // Charts and pictures have other places when the rows below them do.
    chartsOf = '';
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
const readInputs: ReadInputs = (inputs) => ask('find', { inputs });
const askAudit: AskAudit = (at) => ask<AuditPage>('view', { audit: at });
function visitFinding(target: string, tool?: string) {
  if (locked.value || draft.value) return;
  closeTools();
  goTo(target, tool);
}
const earlierFile = earlierWorkbook({
  ask,
  editor,
  sheet: () => activeTab.value?.name ?? '',
  say: (text) => (message.value = text),
});
/** The copy that was saved last, and what was found when it was read back. */
const copyMade = shallowRef<OpenedFile>(),
  checkingCopy = ref(false),
  copyFound = shallowRef<CopyReport>(),
  copyProblem = ref('');
watch(copyMade, () => {
  copyFound.value = undefined;
  copyProblem.value = '';
});
async function inspectCopy() {
  const copy = copyMade.value;
  if (!copy) return;
  checkingCopy.value = true;
  if (copyFound.value) return;
  copyProblem.value = '';
  try {
    const report = await checkCopy(copy, props.file);
    if (copy === copyMade.value) copyFound.value = report;
  } catch (e) {
    if (copy === copyMade.value) copyProblem.value = reason(e);
  }
}
function openCopy() {
  if (copyMade.value) openTool('data-studio', [copyMade.value]);
  checkingCopy.value = false;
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
  // A value from the list has the form of the workbook already.
  const chosen = op.value === 'equals' && choices.value.length;
  apply([...rest, { col, op: op.value, value: chosen ? value.value : asKept(value.value, numbers.value) }], sort.value);
}
function order(desc: boolean) {
  const col = selected.value;
  const rule = { col, number: numeric.value, desc };
  if (sortHere.value)
    apply(
      filters.value,
      sort.value.map((s) => (s.col === col ? rule : s)),
    );
  else if (sort.value.length < 5) apply(filters.value, [...sort.value, rule]);
  else error.value = 'This view already sorts by five columns. Clear the sort before adding another column.';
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
    const text = asKept(needle.value, numbers.value);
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
const replaceAll = () => {
  const [from, to] = [needle.value, replacement.value].map((text) => asKept(text, numbers.value));
  return editor.update('change', { operation: 'replace', needle: from, replace: to });
};
/** Whether the settings of the file are open. */
const setting = ref(false);
async function saveSettings(next: Numbers, manual: boolean) {
  setting.value = false;
  await kept.set('numbers', isUsual(next) ? undefined : next).catch(fail);
  if (manual !== !!meta.value?.aside?.manual) await editor.layout({ op: 'calcMode', manual });
  grid.value?.focus();
}
const scope = computed(() => {
  const view = meta.value;
  if (!view) return;
  const selection = range.value;
  const blocked = view.savedHeading !== 1 || view.heading !== 1;
  const unsaved = !!(
    state.value?.dirty ||
    state.value?.changes ||
    state.value?.changedSheets?.length ||
    state.value?.stages ||
    draft.value
  );
  // Check records only when Send to opens. A new view or selection gets its own scope,
  // so a late answer cannot populate a different selection or invalidate a pending copy.
  const result = shallowReactive({
    ...savedScope({ all: 0, visible: [] }, selection),
    hiddenColumns: view.hiddenColumns,
    // A sheet that is only busy for a moment still has the same rows, so that must not make this another selection.
    get dirty() {
      return unsaved || locked.value;
    },
    blocked: blocked ? 'Use a saved list with headings in the first visible row of the file.' : 'Checking saved rows…',
    async prepare() {
      if (blocked || result.dirty || !result.blocked || !/\.(?:csv|tsv|xlsx)$/i.test(props.file.name)) return;
      try {
        const rows = await ask<SavedRows>('view', { saved: true });
        if (!rows || view !== meta.value) return;
        Object.assign(result, savedScope(rows, selection));
        result.blocked = '';
      } catch {
        result.blocked = 'Could not check the saved rows. Save a smaller list and open it first.';
      }
    },
  });
  return result;
});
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
    const text = gridText(a, (r, c) => {
      const row = data.data[r - a.firstRow]!,
        i = c - a.firstColumn;
      return showCell(row.values[i]!, row.styles[i]?.[0], numbers.value);
    });
    if (text == null || !(await copyText(text))) error.value = 'Could not copy the selected cells.';
    else await remember(a);
  } catch (e) {
    fail(e);
  }
}
/** Keeps formulas and looks of the copied cells for Paste special. */
async function remember(a: typeof range.value) {
  copied.value = undefined;
  const h = a.lastRow - a.firstRow + 1,
    w = a.lastColumn - a.firstColumn + 1;
  if (h * w > 10000 || !editable.value) return;
  const from = address.value;
  const columns = sequence(a.firstColumn, w);
  const data = await ask<Data>('window', { copy: true, full: true, rows: sequence(a.firstRow, h), columns }).catch(
    () => undefined,
  );
  if (!data) return;
  copied.value = {
    address: from,
    columns: columns.map((c) => shownColumns.value[c - 1]!),
    widths: columns.map((c) => resolvedWidths.value[c - 1] || 120),
    rows: data.data.map((row) => ({
      source: row.source,
      cells: columns.map((c, i) => {
        const [kind, raw, formula] = row.cells?.[i] ?? ['text', row.values[i] ?? '', null];
        const style = styleOfCell(row.styles[i]?.[1], row.extra?.[c]);
        return { kind, raw, formula, style: { ...formatOf(kind, raw, row.values[i] ?? ''), ...style } };
      }),
    })),
  };
}
/** What a copy with values only leaves out, from the workbook and from this sheet. */
const omitted = computed(() => {
  const lost = { charts: charts.value.length, outside: 0, pictures: pictures.count.value };
  return [fileNotices.value.omitted, leftOut(lost, 'this copy')].filter(Boolean).join(' ');
});
function save() {
  const loss = omitted.value ? ' ' + omitted.value : '';
  void action('Saving visible rows…' + loss, async () => {
    const choice = await call('pickSave', { name: props.file.name.replace(/\.[^.]+$/, '') + '-visible.csv' });
    if (!choice) return;
    if (await ask('csv', {}, choice.grant)) message.value = 'Saved a CSV copy of the visible rows.' + loss;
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
/** The sheet that is printed. The dialog stays open while a kept page is read again. */
const printing = shallowRef<{ page: Page | null | undefined; address: string; sheet: string; several: boolean }>();
function closePrint() {
  printing.value = undefined;
  void nextTick(() => grid.value?.focus());
}
function openPrint() {
  if (draft.value || locked.value || !meta.value) return;
  const several = tabs.value.filter((tab) => !tab.hidden).length > 1;
  printing.value = { page: meta.value.aside?.page, address: address.value, sheet: meta.value.name, several };
}
const sequence = (from: number, n: number) => Array.from({ length: n }, (_, i) => from + i);
/** What printing has to know of a sheet. The one on the screen has the widths that were found for it. */
const paperSource = (m: Meta, widths: number[]): Source => ({
  ...m,
  file: props.file.name,
  frozen: { rows: m.frozenRows ?? 0, columns: m.frozen },
  widths,
  fresh: fresh.value,
});
async function readPages(scope: Scope): Promise<PaperSheet[]> {
  if (!meta.value || partial.value) throw Error('The sheet is still being read. Try again.');
  const m = meta.value,
    here = opened.value;
  const own = { ...paperSource(m, resolvedWidths.value), frozen: frozen.value };
  if (scope !== 'file') return [{ data: await readPaper(ask, own, scope, range.value), page: m.aside?.page }];
  const out: PaperSheet[] = [];
  let left = MOST;
  for (const tab of tabs.value.filter((tab) => !tab.hidden)) {
    const name = tab.source ?? tab.name;
    const query = { filters: [], sort: [] };
    const get: typeof ask = (what, params) => ask(what, name === here ? params : { sheet: name, query, ...params });
    const there = name === here ? m : await get<Meta>('open', { preview: false });
    if (!there) throw Error('The cells changed meanwhile. Try again.');
    let source = own;
    if (name !== here) {
      const columns = sequence(1, Math.min(256, there.columns));
      const top = there.rows && (await get<Data>('window', { rows: sequence(1, Math.min(48, there.rows)), columns }));
      const found = top ? fit(top.data.map((row) => row.values)) : [];
      source = paperSource(
        { ...there, name: tab.name },
        columns.map((c) => there.widths[c - 1] || found[c - 1]!),
      );
    }
    const { area } = there.aside?.page ?? {};
    const data = await readPaper(get, source, area ? 'area' : 'sheet', undefined, left).catch((e: unknown) => {
      if (e instanceof EmptySheet) return;
      throw e;
    });
    if (!data) continue;
    left -= data.rows.length * data.columns.length;
    out.push({ data, page: there.aside?.page });
  }
  if (!out.length) throw Error('This file is empty.');
  return out;
}
const keepPage = (page: Page) => editor.layout({ op: 'pageSetup', page });
/** The cells that were copied last, as they were at that moment. */
const copied = shallowRef<Copied>();
const pasting = ref(false);
async function pasteSpecial(part: Part, turned: boolean) {
  const from = copied.value,
    to = currentLayoutCoords();
  pasting.value = false;
  if (!from) return;
  if (part === 'widths') await editor.layout({ op: 'columnWidths', at: to.c, widths: from.widths });
  else
    await editor.run(async () => {
      const at = { row: range.value.firstRow, column: range.value.firstColumn };
      const [down, right] = [from.rows.length, from.columns.length];
      const rows = sequence(at.row, turned ? right : down),
        wide = turned ? down : right;
      await reach(rows.at(-1)!, at.column + wide - 1);
      const columns = shownColumns.value.slice(at.column - 1, at.column - 1 + wide);
      if (rows.at(-1)! > (meta.value?.rows ?? 0) + room.value.rows || columns.length < wide)
        throw Error('The cells do not fit here. Clear the filter and the sorting, or choose a cell further up.');
      // Hidden and filtered rows are not in the grid, so the file says which rows these are.
      const there = await ask<Data>('window', { rows, columns: [at.column] });
      if (there?.data.length !== rows.length) throw Error('The cells changed meanwhile. Try again.');
      const edits = special(from, { ...at, rows: there.data.map((r) => r.source), columns }, part, turned);
      if (edits.length) await editor.update('change', { view: true, edits });
    });
  grid.value?.focus();
}
const areaStep = () => {
  const { r, c, lastR, lastC } = currentLayoutCoords();
  return { firstRow: r, lastRow: lastR, firstColumn: c, lastColumn: lastC };
};
function changeArea(step: Record<string, unknown>) {
  const area = areaStep();
  if (area.firstRow && area.lastRow) return void editor.layout({ ...area, ...step });
  error.value = unread;
}
const hasRule = computed(() => {
  const { r, c, lastR, lastC } = currentLayoutCoords();
  const over = ([a, b, d, e]: number[]) => a! <= lastR && d! >= r && b! <= lastC && e! >= c;
  return (
    !!meta.value?.aside?.rules.some((areas) => areas.some(over)) ||
    !!state.value?.steps?.some((s) => s.op === 'colourRule' && over([s.firstRow!, s.firstColumn!, s.lastRow!, s.lastColumn!]))
  );
});
/** The kinds, values and formulas of up to 10,000 cells. Columns past the last one are empty. */
async function readCells(row: number, column: number, rows: number, wide: number) {
  const there = Math.max(0, Math.min(wide, (meta.value?.columns ?? 0) - column + 1));
  const out: [string, string, string | null][][] = [];
  const size = Math.max(1, Math.min(256, Math.floor(8192 / Math.max(1, there))));
  for (let i = 0; i < rows; i += size) {
    const list = sequence(row + i, Math.min(size, rows - i));
    const block = await ask<Data>('window', { copy: true, full: true, rows: list, columns: sequence(column, there) });
    if (block?.data.length !== list.length) throw Error('The cells changed meanwhile. Try again.');
    const rest = Array.from({ length: wide - there }, (): [string, string, null] => ['text', '', null]);
    for (const line of block.data) out.push([...(line.cells ?? []), ...rest]);
  }
  return out;
}
/** Whether columns are hidden between the first and the last selected one. */
const hiddenBetween = computed(() => {
  const { c, lastC } = currentLayoutCoords();
  return lastC - c !== range.value.lastColumn - range.value.firstColumn;
});
const lockedHere = computed(() => detail.value?.style?.locked ?? !detail.value?.loose);
const addName = (name: string) => {
  const { firstRow, firstColumn, lastRow, lastColumn } = areaStep();
  if (firstRow && lastRow) void editor.layout({ op: 'name', name, area: [firstRow, firstColumn, lastRow, lastColumn] });
};
const tableArea = computed((): Area => {
  const { r, c, lastR, lastC } = currentLayoutCoords();
  return [r, c, lastR, lastC];
});
/** Selects the cells of one column of a table without its heading. */
async function selectColumn(table: SheetTable, index: number) {
  error.value = '';
  const [top, left, bottom] = table.area;
  const column = columnName(left + index);
  const cells = `${column}${top + (table.headings ? 1 : 0)}:${column}${bottom - (table.totals ? 1 : 0)}`;
  await navigate({ key: '', id: '', name: '', cells, sheet: opened.value });
}
async function filterColumn(table: SheetTable, index: number) {
  await selectColumn(table, index);
  panel.value = 'Filter';
}
/** Whether a table says that this row has its headings. */
const headed = computed(() => meta.value?.aside?.tables?.list.some((t) => t.headings && t.area[0] === meta.value?.heading));
/** What the cells of a column can be. A choice is made for the whole column. */
function columnTypes(table: SheetTable, index: number): MenuEntry[] {
  const f = formatting.value;
  if (!f) return [];
  const items: MenuEntry[] = [
    ...numberItems(f).slice(0, 8),
    { label: 'Tick boxes', icon: 'checklist', disabled: f.disabled, divide: true, run: () => void makeBoxes() },
    { label: 'Dropdown list…', icon: 'choices', disabled: !canQuickLayout.value, run: () => showChecks(true) },
  ];
  return items.flatMap((item) => {
    if (!('run' in item) || !item.run) return [];
    const { run, checked: _, ...rest } = item;
    const chosen = async () => {
      await selectColumn(table, index);
      if (!error.value) run();
    };
    return [{ ...rest, run: () => void chosen() }];
  });
}
/** Goes to the cells a name stands for. */
function goTo(target: string, tool?: string) {
  const [, quoted, bare, cells] = /^(?:'((?:[^']|'')+)'|([^'!]+))!(\$?[A-Z]+\$?\d+(?::\$?[A-Z]+\$?\d+)?)$/i.exec(target) ?? [];
  const name = (quoted?.replaceAll("''", "'") ?? bare ?? '').toLowerCase();
  const tab = tabs.value.find((t) => t.name.toLowerCase() === name);
  if (!cells || !tab?.source) {
    error.value = 'This name does not stand for cells of a sheet here.';
    return;
  }
  const place = { key: '', id: '', name: '', cells: cells.replaceAll('$', '').toUpperCase(), sheet: tab.source };
  void navigate({ ...place, ...(tool ? { tool } : {}) });
}
useShortcuts({ find: openFind, print: openPrint });
const giveBack = shallowRef<InstanceType<typeof GiveBack>>();
const sendTo = shallowRef<InstanceType<typeof SendTo>>();
const layoutStart = ref('');
function showLayout(change = '') {
  layoutStart.value = change;
  panel.value = 'Layout';
}
/** One panel makes lists and other checks. It starts with what was asked for. */
const wantsList = ref(false);
function showChecks(list: boolean) {
  panel.value = panel.value === 'Checks' && wantsList.value === list ? '' : 'Checks';
  wantsList.value = list;
}
async function newSpreadsheet() {
  try {
    openTool('data-studio', [(await call('runTool', { kind: 'sheet.new', handles: [], params: {} })) as OpenedFile]);
  } catch (e) {
    fail(e);
  }
}
async function bulk(change: Promise<unknown>) {
  // The grid is inert until the worker finishes, even after the dialog closes.
  await change;
  grid.value?.focus();
}
function sortBy(desc: boolean) {
  // Numbers sort by size only when every value in view is one. Codes keep their order as text.
  const values = [...(screen.value?.rows.keys() ?? [])]
    .filter((r) => r > (meta.value?.heading ?? 0))
    .map((r) => cell(r, selected.value).trim())
    .filter(Boolean);
  numeric.value = sortHere.value?.number ?? (!!values.length && values.every((v) => looksNumeric(v)));
  order(desc);
}
const formatting = computed(() =>
  meta.value && !partial.value && editable.value
    ? {
        look: currentStyle.value,
        text: detail.value?.cell?.text ?? cell(range.value.firstRow, selected.value),
        disabled: locked.value || !!draft.value,
        apply: (style: StyleOf) => void format(style),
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
  const grouping = (rows: boolean, first: number, last: number): Handlers => {
    const all = meta.value?.aside?.groups,
      list = (rows ? all?.rows : all?.columns) ?? [];
    const near = first && last ? groupAt(list, !!all?.before[rows ? 0 : 1], first, last) : undefined;
    const step = { op: 'group', rows, first, last };
    const [group, ungroup, fold] = rows
      ? (['groupRows', 'ungroupRows', 'foldRows'] as const)
      : (['groupColumns', 'ungroupColumns', 'foldColumns'] as const);
    return {
      [group]: small(step, !!first && !!last),
      [ungroup]: small(
        { ...step, off: true },
        list.some((g) => g.first <= last && first <= g.last),
      ),
      [fold]: { ...small({}, !!near), run: () => near && foldGroup(rows, near) },
    };
  };
  const area = { firstRow: r, lastRow: lastR, firstColumn: c, lastColumn: lastC };
  const open = (name: string, disabled: boolean): Handler => ({ run: () => show(name), disabled, on: panel.value === name });
  const shown = (name: string) => ({ run: () => show(name), on: panel.value === name });
  const analysis = !ready || !meta.value?.columns || !!busy.value;
  return {
    ...tools(still || !ready || !grid.value, editable.value),
    new: { run: () => void newSpreadsheet() },
    open: { run: () => void pickAndOpen() },
    save: { run: showSave, disabled: locked.value || !ready },
    ...(excelFile.value && !fresh.value
      ? { replace: { run: () => (replaceOriginal.value = true), disabled: locked.value || !state.value?.changes } }
      : {}),
    export: { run: () => giveBack.value?.start(), disabled: still || !ready },
    sendTo: {
      run: () => {
        void scope.value?.prepare();
        sendTo.value?.start();
      },
      disabled: !sendTo.value,
    },
    addToNote: { run: () => void sendTo.value?.addLink(), disabled: !sendTo.value },
    remind: { run: () => void sendTo.value?.remindMe(), disabled: !sendTo.value },
    csv: { run: save, disabled: locked.value || !ready },
    ...(/\.[ct]sv$/i.test(props.file.name)
      ? {
          reading: {
            run: () =>
              emit('read', opened.value, {
                ...defaultImportOptions(),
                headerRow: Math.max(0, (meta.value?.savedHeading ?? 1) - 1),
              }),
            // The file is read from the start, so changes have to be saved before.
            disabled: still || !ready || isStreaming.value || !!state.value?.dirty,
            ...(isStreaming.value ? { note: 'smaller files only' } : state.value?.dirty ? { note: 'save a copy first' } : {}),
          },
        }
      : {}),
    print: { run: openPrint, disabled: still || !ready },
    fileSettings: { run: () => (setting.value = true), disabled: still || !ready },
    ...(meta.value?.aside?.manual && editable.value
      ? {
          calculate: {
            run: () => void editor.run(() => editor.update('change', { operation: 'calculate' })),
            disabled: fixed,
          },
        }
      : {}),
    undo: { run: () => void editor.undo(), disabled: still || !state.value?.canUndo },
    redo: { run: () => void editor.undo(true), disabled: still || !state.value?.canRedo },
    edit: { run: () => void editor.begin(), disabled: fixed },
    copy: { run: () => void copy(), disabled: !ready },
    pasteFormulas: open('Paste formulas', fixed),
    pasteSpecial: { run: () => (pasting.value = true), disabled: fixed || !copied.value },
    fill: { run: () => void bulk(editor.fill()), disabled: fixed },
    series: { run: () => void bulk(editor.fill(true)), disabled: fixed },
    clear: { run: () => void bulk(editor.clear()), disabled: fixed },
    find: open('Find', false),
    sortUp: { run: () => sortBy(false), disabled: analysis || still },
    sortDown: { run: () => sortBy(true), disabled: analysis || still },
    ...(sort.value.length ? { clearSort: { run: () => apply(filters.value, []), disabled: still } } : {}),
    filter: open('Filter', !ready),
    saveView: { run: () => views.value?.save(), disabled: analysis || still || !hasFilterOrSort.value },
    slicer: { run: addSlicer, disabled: analysis || still },
    ...(hasFilterOrSort.value ? { original: { run: () => apply([], []), disabled: still } } : {}),
    ...(beforeDrill.value
      ? { back: { run: () => apply(beforeDrill.value!, sort.value, () => (panel.value = 'Summary')), disabled: still } }
      : {}),
    clean: open('Clean', fixed),
    split: open('Split text', fixed),
    dedupe: open('Remove duplicates', fixed || hasFilterOrSort.value),
    compare: open('Compare', locked.value || !ready),
    ...(props.id ? { refreshData: open('Refresh data', fixed || !meta.value?.columns) } : {}),
    earlier: open('Earlier workbook', still || !ready),
    ...(copyMade.value ? { checkCopy: { run: () => void inspectCopy() } } : {}),
    audit: open('Check workbook', analysis || still),
    trace: open('Trace formula', analysis || still || !meta.value?.rows),
    summary: open('Summary', analysis),
    chart: open('Chart', analysis),
    bigNumber: open('Large number', analysis),
    ...(editable.value
      ? {
          ticks: { run: () => void makeBoxes(), disabled: fixed },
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
          ...grouping(true, r, lastR),
          ...grouping(false, c, lastC),
          rowAbove: quick({ op: 'insertRow', at: r }, !!r),
          rowBelow: quick({ op: 'insertRow', at: lastR + 1 }, !!lastR),
          deleteRow: quick({ op: 'deleteRow', at: r }, !!r),
          columnLeft: small({ op: 'insertColumn', at: c }, !!c),
          columnRight: small({ op: 'insertColumn', at: lastC + 1 }, !!lastC),
          deleteColumn: small({ op: 'deleteColumn', at: c }, !!c),
          addSheet: { ...small({}), run: () => askName('addSheet') },
          insertChart: {
            run: () => void insertChart(),
            disabled: fixed || isStreaming.value || !meta.value?.rows,
            ...(isStreaming.value ? { note: 'smaller files only' } : {}),
          },
          insertPicture: {
            run: () => void pictures.insert(),
            disabled: fixed || isStreaming.value || !r || !c,
            ...(isStreaming.value ? { note: 'smaller files only' } : {}),
          },
          choices: isStreaming.value
            ? { run: () => showLayout('choiceList'), disabled: !canQuickLayout.value }
            : { ...small({}, !!r && !!c), run: () => showChecks(true) },
          colourRule: { ...small({}, !!r && !!c), ...shown('Colour rules') },
          checks: { ...small({}, !!r && !!c), run: () => showChecks(false), on: panel.value === 'Checks' && !wantsList.value },
          names: { ...small({}, !!r && !!c), ...shown('Names') },
          table: { ...small({}, !!r && !!c), ...shown('Table') },
          ...(meta.value?.aside?.protected
            ? {
                unprotect: {
                  ...small({ op: 'protect', on: false }, !meta.value.aside.password),
                  ...(meta.value.aside.password ? { note: 'it has a password' } : {}),
                },
              }
            : {
                protect: small({ op: 'protect', on: true }),
                ...(!lockedHere.value
                  ? { lock: { run: () => void format({ locked: true }), disabled: fixed } }
                  : { unlock: { run: () => void format({ locked: false }), disabled: fixed } }),
              }),
          link: { ...small({}, !!r && !!c), run: () => askExtra('link') },
          comment: { ...small({}, !!r && !!c), run: () => askExtra('comment') },
          merge: quick({ op: 'merge', ...area }, !!r && !!lastR && !!c && (r !== lastR || c !== lastC)),
          unmerge: quick({ op: 'unmerge', ...area }, !!r && !!lastR && !!c),
        }
      : {}),
  };
});
const menus = computed(() => sheetMenus(commands.value, formatting.value, { at: zoom.value, set: (n) => (zoom.value = n) }));
const contextMenu = computed((): WorkAction[] => {
  return [
    ...gridMenu(commands.value, [
      ['rowAbove', 'rowBelow', 'deleteRow', 'hideRow', 'unhideRows'],
      ['columnLeft', 'columnRight', 'deleteColumn', 'hideColumn', 'unhideColumns'],
      ['freezeHere', 'unfreeze', 'merge'],
    ]),
    { label: 'Filter this column', icon: iconOf('filter'), divide: true, run: () => show('Filter') },
    { label: 'Print…', icon: iconOf('print'), keys: keyLabel(combo('print')), run: openPrint },
  ];
});

const extra = ref<{ kind: 'link' | 'comment'; value: string; row: number; column: number; address: string }>();
/** The first selected cell gets the link or the comment, also when the selection changes meanwhile. */
function askExtra(kind: 'link' | 'comment') {
  const { r, c } = currentLayoutCoords();
  if (!detail.value || !r || !c) return;
  const value = (kind === 'link' ? detail.value.link : detail.value.comment) ?? '';
  extra.value = { kind, value, row: r, column: c, address: columnName(c) + r };
}
async function saveExtra(text: string) {
  const chosen = extra.value;
  if (!chosen) return;
  extra.value = undefined;
  if (text !== chosen.value) {
    const { kind, row, column } = chosen;
    const place = { firstRow: row, lastRow: row, firstColumn: column, lastColumn: column };
    if (kind === 'comment') await editor.layout({ op: 'note', ...place, text });
    else {
      const at = { row: range.value.firstRow, column: range.value.firstColumn };
      const style: Style = text ? { underline: true, colour: '#0563c1' } : { underline: false, colour: 'auto' };
      const empty = !!text && !detail.value?.cell?.text;
      await editor.layout({ op: 'link', ...place, address: text }, [
        { ...at, style, ...(empty ? { kind: 'text' as const, value: text.replace(/^(mailto:|#)/i, '') } : {}) },
      ]);
    }
  }
  grid.value?.focus();
}
/** A place in this workbook opens here. The address of a web page can be copied; nothing is opened by itself. */
function follow() {
  const to = detail.value?.link;
  if (!to) return;
  const place = /^#(?:(?:'((?:[^']|'')+)'|([^!']+))!)?(\$?[A-Z]+\$?\d+(?::\$?[A-Z]+\$?\d+)?)$/i.exec(to);
  if (!to.startsWith('#')) {
    void copyText(to).then((done) => (message.value = done ? 'The address was copied.' : 'Copying did not work.'));
  } else if (place) {
    const name = (place[1]?.replace(/''/g, "'") ?? place[2] ?? '').toLowerCase();
    const tab = tabs.value.find((t) => t.name.toLowerCase() === name);
    if (name && !tab?.source) error.value = 'The sheet of this link is not in the workbook.';
    else
      void navigate({
        key: '',
        id: '',
        name: '',
        cells: place[3]!.replace(/\$/g, '').toUpperCase(),
        sheet: tab?.source ?? opened.value,
      });
  } else error.value = 'This link leads to a named place. Find it in Excel.';
}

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
  await editor.layout({ op: chosen.op, name: chosen.name.trim() });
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
async function openTab(tab: SheetTab) {
  if (!tab.source || tab.source === opened.value) return;
  await open(tab.source);
  await nextTick();
  // The tabs are built anew while a sheet opens, which would leave the keyboard nowhere.
  if (alive && document.activeElement === document.body) grid.value?.focus();
}
/** Arrows go along the sheets. Enter or Space opens one, as reading a large sheet can take a moment. */
function tabKey(e: KeyboardEvent) {
  const own = e.currentTarget as HTMLElement,
    all = [...own.parentElement!.querySelectorAll<HTMLElement>('[role=tab]')],
    at = all.indexOf(own);
  const to = { ArrowLeft: at - 1, ArrowRight: at + 1, Home: 0, End: all.length - 1 }[e.key];
  if (to === undefined) return;
  e.preventDefault();
  all[(to + all.length) % all.length]?.focus();
}
function shortcut(e: KeyboardEvent) {
  if (tool.value) return;
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
    e.stopPropagation();
    e.preventDefault();
    show('Find');
  } else if (e.key === 'F9' && commands.value.calculate) {
    e.stopPropagation();
    e.preventDefault();
    if (!commands.value.calculate.disabled) commands.value.calculate.run();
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
    <StudioHeader kind="sheet" :name="file.name" :state="partial || opening ? 'Opening…' : editor.label.value" :menus="menus">
      <template #actions
        ><button v-if="linked" class="btn" @click="backToNote(file.handle)">Back to note</button
        ><button class="btn primary" :disabled="locked || partial" @click="showSave">
          <AppIcon name="save" :size="16" />Save a copy
        </button></template
      >
      <template #toolbar>
        <SheetToolbar :commands="commands" :formatting="formatting" :painting="painting" @paint="paint">
          <template #views>
            <SavedViews
              ref="views"
              :key="opened"
              :sheet="opened"
              :filters="filters"
              :sort="sort"
              :columns="meta?.sourceColumns ?? []"
              :headings="headings"
              :in-file="meta?.aside?.views"
              :kept="kept"
              :disabled="!meta || !!busy || locked || !!draft"
              :ready="!!meta && !busy"
              :editable="editable"
              :say="() => ask<{ view?: WrittenView; why?: string }>('view', { say: true })"
              :change="editor.layout"
              @show="apply"
              @message="message = $event"
              @failed="error = $event"
            />
          </template>
          <ToolGroup v-if="meta && address && !partial && scope" :line="false" @click="scope.prepare()">
            <SendTo
              note-shortcut
              ref="sendTo"
              :file="file"
              :sheet="opened"
              :cells="address"
              :rows="selectionRows"
              :scope="scope"
              :can-link-table="!scope.dirty && !sort.length && !filters.length"
            />
          </ToolGroup>
          <GiveBack
            ref="giveBack"
            :file="file"
            :ask="ask"
            :selection="range"
            :omitted="omitted"
            :disabled="partial || locked || !!draft"
            @copied="copyMade = $event"
          />
        </SheetToolbar>
      </template>
    </StudioHeader>
    <GridTools
      v-if="tool"
      :tool="tool"
      :commands="commands"
      :grid="grid"
      :selection="range"
      :address="address"
      :labels="reachable"
      :position="position"
      :reach="reach"
      @close="tool = undefined"
    />
    <div class="row info" role="status" v-if="editor.progress.value">
      Filling {{ editor.progress.value.toLocaleString() }} rows…<button class="btn" @click="editor.cancelFill">
        Cancel fill
      </button>
    </div>
    <div v-if="busy" class="row info" role="status">
      {{ busy }}<button v-if="!state?.changes" class="btn quiet" @click="stop">Cancel</button>
    </div>
    <div v-if="error || message" class="row info" :role="error ? 'alert' : 'status'">
      {{ error || message }}<button v-if="!busy && partial" class="btn" @click="open(sheet)">Try again</button
      ><button v-else-if="!error && copyMade && message.startsWith('Saved a checked')" class="btn" @click="inspectCopy">
        Check the copy
      </button>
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
          :value="chosenItem"
          @change="chooseItem(dropdown[Number(($event.target as HTMLSelectElement).value)])"
        >
          <option value="" disabled>Choose a value</option>
          <option v-for="(item, i) in dropdown" :key="i" :value="i">{{ item.text }}</option>
        </select>
        <template v-if="draft"
          ><button class="btn primary" :disabled="locked" @click="editor.commit()">Apply</button
          ><button class="btn" :disabled="locked" @click="editor.cancel">Cancel</button></template
        >
        <button v-if="detail?.link && !draft" class="btn quiet follow" :title="detail.link" @click="follow">
          <AppIcon name="link" :size="16" />{{ detail.link.startsWith('#') ? 'Go to' : 'Copy address' }}
        </button>
        <button
          v-if="detail?.comment && !draft"
          class="btn quiet remark"
          :title="detail.comment"
          :aria-label="'Comment: ' + detail.comment"
          :disabled="!commands.comment || commands.comment.disabled"
          @click="askExtra('comment')"
        >
          <AppIcon name="note" :size="16" /><span class="clip">{{ detail.comment }}</span>
        </button>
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
      <div v-if="!confirmed && meta.heading > 1 && !headed" class="row info">
        Row {{ meta.heading }} looks like the heading.
        <button class="btn" @click="confirmed = true">Use row {{ meta.heading }}</button>
      </div>
      <div v-if="/\.ods$/i.test(file.name)" class="info" role="status">
        Saving creates an Excel copy of this sheet’s values and your edits. Other sheets and original formulas and formatting stay
        in the ODS file.
      </div>
      <div v-if="trouble" class="info" role="status">{{ trouble }}</div>
      <div v-if="noResult" class="info" role="status">
        {{ detail?.empty ? 'This formula stays empty. ' + detail.empty : 'This formula has no saved result.' }}
      </div>
      <div v-else-if="detail?.cell?.formula != null && detail.cell.doubtful" class="info" role="status">
        {{ state?.waiting ? earlier : detail.made ? madeBefore : 'Showing the saved result. Check this formula in Excel.' }}
      </div>
      <div v-if="fileNotices.warning" class="info" role="status">
        <strong v-if="!state?.changes && !draft">{{ fileNotices.found }}</strong>
        <strong v-else>{{ excelFile ? fileNotices.kept : fileNotices.omitted }}</strong>
        {{ fileNotices.warning }}
      </div>
      <div v-if="notices" class="info notices scroll">{{ notices }}</div>
      <div v-if="viewSummary" class="row info">
        <span class="clip grow" role="status" :title="viewSummary">{{ viewSummary }}</span>
        <button
          v-if="commands.clearSort"
          class="btn quiet"
          :disabled="commands.clearSort.disabled"
          @click="commands.clearSort.run()"
        >
          Clear sort
        </button>
      </div>
      <div class="area">
        <SlicerStrip
          v-if="slicers[opened]?.length && !partial"
          ref="strip"
          v-model="slicers[opened]!"
          :filters="filters"
          :columns="meta.sourceColumns"
          :headings="headings"
          :scope="meta"
          :busy="!!busy || locked || !!draft"
          :read="(columns) => ask('view', { slices: columns })"
          @apply="(next) => apply(next, sort, () => strip?.focus())"
        />
        <WorkGrid
          v-if="(meta.rows && meta.columns) || (room.rows && room.columns.length)"
          :key="opened"
          ref="grid"
          :rows="meta.rows"
          :columns="meta.columns"
          :room-rows="room.rows"
          :room-columns="room.columns.length"
          :row-label="rowLabel"
          :column-label="(c) => letters[c - 1]!"
          :label="meta.name"
          :cell="shown"
          :next-filled="nextFilled"
          :widths="resolvedWidths"
          :zoom="zoom"
          :frozen-rows="pinned?.rows ?? (meta.frozenRows || meta.heading)"
          :frozen-columns="pinned?.columns ?? meta.frozen"
          v-model:selection="range"
          :editable="editable"
          :freezable="canQuickLayout"
          :floats="floats"
          :menu="contextMenu"
          :rail="railWidth"
          :inert="!!draft || changing"
          :class="{ painting }"
          @keydown="gridKey"
          @pointerup="painted"
          @dblclick="($event.target as HTMLElement).closest('[role=gridcell]') && editor.begin()"
          @paste="editor.paste"
          @fill="editor.fill()"
          @freeze="(rows, columns) => editor.layout(rows || columns ? { op: 'freeze', rows, columns } : { op: 'unfreeze' })"
          @viewport="viewport"
          @copy="copy"
        >
          <template #rail="{ row, column }"
            ><HeadingRail
              v-for="rail in [row ? rowRail(row) : columnRail(column)].filter((r) => !!r)"
              :key="row ? 'row' : 'column'"
              :rail="rail"
              :rows="!!row"
              :name="row ? String : (n) => columnName(n)"
              :still="!canQuickLayout || isStreaming"
              @fold="foldGroup(!!row, $event)"
          /></template>
          <template #cell="{ row, column, text, raw }"
            ><span
              class="entry clip"
              :title="unverified(row, column) ? (state?.waiting ? earlier : 'Check this formula in Excel.') + ' ' + raw : raw"
              :class="{
                waiting: !screen?.rows.has(row),
                unverified: unverified(row, column),
                noted: screen?.rows.get(row)?.notes?.includes(column),
              }"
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
              ><TickBox
                v-if="tickAt(row, column) !== undefined"
                :on="!!tickAt(row, column)"
                :still="!editable"
                @toggle="
                  grid?.select(row, column);
                  void tick();
                " /><span v-else-if="turnOf(row, column)" :style="turnOf(row, column)">{{ text }}</span
              ><template v-else>{{ text }}</template
              ><button
                v-if="dropdown?.length && !draft && editable && row === range.firstRow && column === range.firstColumn"
                class="choose"
                tabindex="-1"
                aria-label="Choose a value"
                title="Choose a value (Alt+↓)"
                :disabled="locked"
                @pointerdown.stop.prevent
                @dblclick.stop
                @click.stop="openValues"
              >
                <AppIcon name="chevron-down" :size="14" /></button></span
          ></template>
          <template v-if="pictures.placed.value.length" #pane="{ paper, start }">
            <SheetPictures
              v-model:chosen="chosenPicture"
              v-model:held="heldPicture"
              :pictures="pictures.placed.value"
              :paper="paper"
              :start="start"
              :of="pictures.of"
              :settled="pictures.settled.value"
              :editable="editable && !locked && !draft && !isStreaming && !meta.aside?.protected"
              @change="pictures.change"
              @describe="pictures.describe"
              @remove="pictures.remove"
              @want="pictures.want"
              @near="pictures.near"
            />
          </template>
          <template v-if="charts.length" #float="{ left, top, cellAt, scale }">
            <SheetCharts
              ref="layer"
              v-model:chosen="chosen"
              :charts="charts"
              :left="left"
              :top="top"
              :cell-at="cellAt"
              :scale="scale"
              :editable="editable && !locked && !draft && !isStreaming"
              @place="placeChart"
              @edit="editChart"
              @remove="removeChart"
            />
          </template>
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
        <AuditPanel
          v-else-if="panel === 'Check workbook'"
          :scope="meta"
          :tabs="tabs"
          :sheet="opened"
          :ask="askAudit"
          :busy="locked || !!draft"
          :editable="editable"
          @visit="visitFinding"
          @close="closeTools"
        />
        <TracePanel
          v-else-if="panel === 'Trace formula'"
          :address="address"
          :cell="detail?.cell"
          :scope="meta"
          :sheet="activeTab?.name ?? meta.name"
          :tabs="tabs"
          :trace="trace"
          :inputs="readInputs"
          :scan="(params) => ask<UsesPage>('find', params)"
          :busy="locked || !!draft"
          :waiting="state?.waiting"
          @visit="goTo"
          @close="closeTools"
        />
        <EarlierPanel
          v-else-if="panel === 'Earlier workbook'"
          :work="earlierFile"
          :busy="locked || !!draft"
          :editable="editable"
          @visit="goTo"
          @close="closeTools"
        />
        <ChartPanel
          v-else-if="panel === 'Chart settings' && chart"
          :chart="chart"
          :busy="locked"
          @change="(look) => editor.layout({ op: 'chart', id: chart!.id, look })"
          @remove="removeChart(chart.id)"
          @close="closeTools"
        />
        <NumberPanel
          v-else-if="panel === 'Large number' && address"
          :address="address"
          :scope="meta"
          :busy="locked || !!draft"
          :why="noNumber"
          :read="
            (areas: Cells[], place?: [number, number]) =>
              ask<{ figures: Found[]; free: [number, number]; taken?: boolean }>('view', { figures: areas, place })
          "
          @put="putNumber"
          @close="closeTools"
        />
        <RulesPanel
          v-else-if="panel === 'Colour rules'"
          :address="address"
          :busy="!canQuickLayout"
          :has="hasRule"
          @rule="(rule) => changeArea({ op: 'colourRule', ...rule })"
          @clear="changeArea({ op: 'clearRules', what: 'colours' })"
          @close="closeTools"
        />
        <ChecksPanel
          v-else-if="panel === 'Checks'"
          :address="address"
          :busy="!canQuickLayout"
          :check="detail?.check"
          :newer="meta.aside?.newerChecks"
          :list="wantsList"
          @check="(check) => changeArea({ op: 'dataCheck', ...check })"
          @clear="changeArea({ op: 'clearRules', what: 'checks' })"
          @close="closeTools"
        />
        <TidyPanel
          v-else-if="panel === 'Split text' || panel === 'Remove duplicates'"
          :mode="panel"
          :address="address"
          :rows="range.lastRow - range.firstRow + 1"
          :columns="range.lastColumn - range.firstColumn + 1"
          :at="{ row: range.firstRow, column: range.firstColumn }"
          :heading="meta.heading"
          :names="headings.slice(range.firstColumn - 1, range.lastColumn)"
          :revision="state?.revision ?? 0"
          :hidden="hiddenBetween"
          :busy="locked || !!draft"
          :read="readCells"
          :put="editor.putParts"
          :change="(edits) => editor.run(() => editor.change(edits))"
          @close="closeTools"
        />
        <NamesPanel
          v-else-if="panel === 'Names'"
          :address="address"
          :busy="!canQuickLayout"
          :names="meta.aside?.names ?? []"
          @add="addName"
          @remove="(name) => editor.layout({ op: 'name', name })"
          @go="goTo"
          @close="closeTools"
        />
        <SheetRefresh
          v-else-if="panel === 'Refresh data' && id"
          :key="opened"
          :tab="id"
          :file="file"
          :sheet="opened"
          :address="address"
          :rows="meta.rows"
          :columns="meta.sourceColumns"
          :filtered="hasFilterOrSort"
          :excel="excelFile"
          :revision="state?.revision ?? 0"
          :busy="locked || !!draft || !editable"
          :kept="kept"
          :position="position"
          :read="readCells"
          :change="(edits) => editor.run(() => editor.change(edits))"
          :paste="
            (row, column, text) =>
              editor.run(() => editor.update('change', { operation: 'paste', row, column, text, formulas: true }))
          "
          @close="closeTools"
        />
        <TablePanel
          v-else-if="panel === 'Table'"
          :address="address"
          :area="tableArea"
          :busy="!canQuickLayout"
          :tables="meta.aside?.tables"
          :types="columnTypes"
          @make="(wish) => changeArea({ op: 'table', wish })"
          @change="(name, step) => editor.layout({ op: 'changeTable', table: name, ...step })"
          @remove="(name) => editor.layout({ op: 'dropTable', table: name })"
          @filter="filterColumn"
          @close="closeTools"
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
          :source="endOf(range.firstRow)"
          :column="shownColumns[range.firstColumn - 1] ?? 0"
          :source-last="endOf(range.lastRow)"
          :column-last="shownColumns[range.lastColumn - 1] ?? 0"
          :filtered="!!(sort.length || filters.length)"
          :locked="locked || !!draft"
          :streaming="isStreaming"
          @close="closeTools"
        />
        <WindowActions
          v-else-if="['Compare', 'Save a copy', 'Clean'].includes(panel)"
          :panel="panel"
          :file="file"
          :omitted="omitted"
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
          @copied="copyMade = $event"
          @check="inspectCopy"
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
            <button type="button" class="btn" :disabled="locked || !editable || !needle" @click="editor.run(() => replaceAll())">
              Replace all
            </button>
          </form>
          <div v-else class="stack">
            <strong>Column {{ letters[selected - 1] }}</strong>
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
            <button class="btn" :disabled="locked || loadingChoices || !!draft" @click="filter">Apply filter</button>
            <h3>Sort this view</h3>
            <p class="hint">Whole rows move together. Add a column to break ties. Original order clears filters too.</p>
            <ol v-if="sortOrder.length">
              <li v-for="(rule, i) in sortOrder" :key="i">{{ rule }}</li>
            </ol>
            <label><input type="checkbox" v-model="numeric" />Sort as numbers</label>
            <button class="btn" :disabled="locked || !!draft" @click="order(false)">Sort ascending</button>
            <button class="btn" :disabled="locked || !!draft" @click="order(true)">Sort descending</button>
            <p v-for="(f, i) of filters" :key="i">{{ labels[f.col - 1] }} {{ said(f) }}</p>
          </div>
        </SidePanel>
      </div>
      <StatusBar v-model:zoom="zoom" class="sheets">
        <div role="tablist" aria-label="Sheets" class="tabs">
          <button
            v-for="(t, i) of tabs"
            :key="(t.source ?? 'new') + t.name"
            :disabled="locked || !!draft"
            role="tab"
            :aria-label="t.name + (t.hidden ? ', Hidden' : '') + (t.removed ? ', Deleted' : '') + (t.source ? '' : ', New')"
            :aria-selected="t.source === opened"
            :tabindex="t.source === opened ? 0 : -1"
            class="btn quiet"
            :class="{ removed: t.removed }"
            :style="{ order: i }"
            @click="openTab(t)"
            @dblclick="t.source === opened && !tabItems[0]?.disabled && askName('renameSheet')"
            @keydown="tabKey"
          >
            {{ t.name }}{{ t.hidden ? ' · Hidden' : '' }}{{ t.source ? '' : ' · New' }}
          </button>
        </div>
        <div v-if="excelFile && editable && activeTab" :style="{ order: tabs.indexOf(activeTab) }">
          <DropMenu :label="'Options for ' + activeTab.name" :disabled="locked || !!draft" :items="tabItems" />
        </div>
        <button
          v-if="commands.addSheet"
          class="btn quiet add"
          :style="{ order: tabs.length }"
          title="New sheet"
          aria-label="New sheet"
          :disabled="commands.addSheet.disabled"
          @click="commands.addSheet.run()"
        >
          <AppIcon name="plus" :size="16" />
        </button>
        <template #right>
          <button
            v-if="state?.waiting && commands.calculate"
            class="btn quiet"
            :disabled="commands.calculate.disabled"
            title="Calculate now (F9)"
            @click="commands.calculate.run()"
          >
            {{ plural(state.waiting, 'formula') }} to calculate
          </button>
          <button
            v-if="!isUsual(numbers)"
            class="btn quiet"
            title="Form of numbers and dates. Settings of this file"
            :disabled="commands.fileSettings?.disabled"
            @click="setting = true"
          >
            {{ sample(numbers) }}
          </button>
          <span>{{ rowWords }}</span><template v-if="stats"
            ><span v-if="stats.sum != null"
              >Sum {{ showNumber(stats.sum, numbers) }} · Average {{ showNumber(stats.average ?? 0, numbers) }}</span
            ><span>Count {{ stats.count }}</span></template
          >
        </template>
      </StatusBar>
    </template>
    <ContextMenu ref="values" label="Values" />
    <SavedCopy
      v-if="checkingCopy && copyMade"
      :name="copyMade.name"
      :report="copyFound"
      :problem="copyProblem"
      @open="openCopy"
      @close="checkingCopy = false"
    />
    <PrintSheet
      v-if="printing"
      v-bind="printing"
      :keeps="excelFile && editable && !hasFilterOrSort && !isStreaming"
      :busy="locked || partial"
      :read="readPages"
      :keep="keepPage"
      @close="closePrint"
    />
    <ModalDialog v-if="recovered" title="Restore workbook edits?" @close="() => {}">
      <p>Restore the local recovery copy for {{ meta?.name }}? Your file has not changed.</p>
      <div class="row">
        <button class="btn primary" :disabled="locked" @click="editor.restore">Restore edits</button>
        <button class="btn" :disabled="locked" @click="editor.clearRecovery">Discard recovery copy</button>
      </div>
    </ModalDialog>
    <FileSettings
      v-if="setting"
      :numbers="numbers"
      :manual="excelFile && !!meta?.aside?.manual"
      :why="noMode"
      :lasting="kept.lasting.value"
      @close="setting = false"
      @save="saveSettings"
    />
    <PasteSpecial
      v-if="pasting && copied"
      :from="copied.address"
      :to="address.split(':')[0]!"
      :widths="canQuickLayout && !isStreaming"
      @close="pasting = false"
      @paste="pasteSpecial"
    />
    <span v-if="pictures.placed.value.length" id="sheet-picture-keys" class="sr"
      >Arrows move the picture, with Alt they change its size. Enter describes it. Delete removes it.</span
    >
    <PictureText
      v-if="describing"
      :value="describing.text"
      :busy="changing"
      @save="pictures.saveText"
      @close="pictures.closeText"
    />
    <CellExtra
      v-if="extra"
      :kind="extra.kind"
      :address="extra.address"
      :value="extra.value"
      :busy="changing"
      @save="saveExtra"
      @close="extra = undefined"
    />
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
      <p v-if="fileNotices.kept">{{ fileNotices.kept }}</p>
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
  --ref-0: #1556b9;
  --ref-1: #8e3398;
  --ref-2: #086641;
  --ref-3: #a33626;
  --ref-4: #915909;
}
[data-theme='dark'] .book {
  --ref-0: #9fc1ff;
  --ref-1: #efb4ff;
  --ref-2: #8ee4c0;
  --ref-3: #ffb7ab;
  --ref-4: #ffd69c;
}
@media (prefers-color-scheme: dark) {
  [data-theme='system'] .book {
    --ref-0: #9fc1ff;
    --ref-1: #efb4ff;
    --ref-2: #8ee4c0;
    --ref-3: #ffb7ab;
    --ref-4: #ffd69c;
  }
}
[data-theme='contrast'] .book {
  --ref-0: var(--ink);
  --ref-1: var(--ink);
  --ref-2: var(--ink);
  --ref-3: var(--ink);
  --ref-4: var(--ink);
}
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
/* The table keeps some room between the slicers and a wide summary. */
.area:has(> .slicers) :deep(.pivot) {
  max-width: min(720px, calc(100% - 480px));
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
  inset: 0 0 0 auto;
  display: grid;
  place-items: center;
  width: 24px;
  color: inherit;
}
.choose {
  position: absolute;
  inset: 50% 0 auto auto;
  display: grid;
  place-items: center;
  width: 24px;
  height: min(24px, 100%);
  padding: 0;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 4px;
  transform: translateY(-50%);
}
.entry:has(.filter-heading, .choose) {
  padding-right: 24px;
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
/* The corner that says a cell has a comment. */
.noted::after {
  content: '';
  position: absolute;
  inset: 0 0 auto auto;
  border: 3px solid;
  border-color: var(--action) var(--action) transparent transparent;
}
.formula .remark {
  max-width: 220px;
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
  padding: 4px 16px;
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
.formula select {
  flex: none;
  width: auto;
  max-width: 200px;
}
.formula textarea {
  min-width: 0;
  min-height: 24px;
  resize: vertical;
  font: inherit;
  line-height: 1.35;
  background: transparent;
  color: inherit;
  border: none;
  flex: 1;
}
/* A low window, such as at 200% zoom, keeps its height for the cells. */
@media (max-height: 420px) {
  .formula {
    min-height: 28px;
  }
  .info {
    min-height: 0;
    padding-block: 1px;
    font-size: 12px;
    line-height: 1.35;
  }
  .info .btn {
    min-height: 24px;
    height: 24px;
    padding-inline: 8px;
    font-size: 12px;
  }
  .notices {
    max-height: 34px;
  }
}
/* The menu of the open sheet stands beside its tab, but a list of tabs can hold only tabs. */
.tabs {
  display: contents;
}
.sheets :deep(button[aria-selected='true']) {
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
