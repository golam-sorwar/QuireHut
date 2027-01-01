<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId, watch } from 'vue';
import { copyText } from '@/lib/clipboard';
import { label as keyLabel, mac, modals, useVisible } from '@/lib/shortcuts';
import AppIcon from '@/components/AppIcon.vue';
import type { WorkAction } from '@/components/work/action';
import {
  AUTO_FIT_COLUMNS,
  AUTO_FIT_ROWS,
  MAX_AUTO_COLUMN_WIDTH,
  MIN_AUTO_COLUMN_WIDTH,
  autoFitColumn,
  clamp,
  columnAt,
  columnName,
  formatCellOverflow,
  gridText,
  measureTextWidth,
  rowWindow,
  type GridRange,
  type Spot,
} from './grid';

const props = withDefaults(
  defineProps<{
    editable?: boolean;
    /** Whether the lines beside the headings can be dragged to freeze rows and columns. */
    freezable?: boolean;
    rows: number;
    columns: number;
    /** Empty rows and columns after the last ones. They can be selected, but no whole row, column or sheet has them. */
    roomRows?: number;
    roomColumns?: number;
    cell: (row: number, column: number) => string;
    // Windowed grids can resolve jumps outside the loaded rows in their worker.
    nextFilled?: (row: number, column: number, direction: string) => Promise<{ row: number; column: number } | undefined>;
    label?: string;
    rowLabel?: (row: number) => string;
    columnLabel?: (column: number) => string;
    widths?: readonly number[];
    frozenRows?: number;
    frozenColumns?: number;
    zoom?: number;
    /** What lies on the cells. The grid scrolls far enough to reach all of it. */
    floats?: readonly (Spot & { width: number; height: number })[];
    menu?: readonly WorkAction[];
    /** Room that the heading of each row keeps for its `rail`, in pixels. */
    rail?: number;
  }>(),
  {
    label: 'Table',
    rowLabel: String,
    columnLabel: columnName,
    zoom: 100,
    frozenRows: 0,
    frozenColumns: 0,
    rail: 0,
    roomRows: 0,
    roomColumns: 0,
  },
);
const emit = defineEmits<{
  freeze: [rows: number, columns: number];
  fill: [];
  copy: [event: Event];
  viewport: [rows: number[], columns: number[]];
}>();
const selection = defineModel<GridRange>('selection');
const id = useId();
const grid = ref<HTMLElement>();
const width = ref(640),
  height = ref(320),
  left = ref(0),
  top = ref(0);
const scale = computed(() => clamp(props.zoom, 50, 300) / 100);
const fontSize = computed(() => Math.max(12, Math.round(13 * scale.value)));
const line = computed(() => Math.max(24, Math.round(28 * scale.value)));
/** The width of a column that is only there because something lies past the last one. */
const blank = computed(() => Math.round(120 * scale.value));
const lastRow = computed(() => props.rows + props.roomRows),
  lastColumn = computed(() => props.columns + props.roomColumns);
const deep = computed(() =>
  Math.max(lastRow.value, ...(props.floats ?? []).map((f) => f.row + Math.ceil(((f.y + f.height) * scale.value) / line.value))),
);
const vertical = computed(() => {
  const all = rowWindow(deep.value, line.value, height.value, top.value, props.frozenRows);
  return { ...all, rows: all.rows.filter((r) => r <= lastRow.value) };
});
const sizes = ref<Record<number, number>>({});
let measureCtx: CanvasRenderingContext2D | null | undefined;
function getMeasureCtx() {
  if (measureCtx === undefined) {
    measureCtx = typeof document !== 'undefined' ? document.createElement('canvas').getContext('2d') : null;
  }
  return measureCtx;
}
function measureWithFont(text: string, sizePx: number) {
  const ctx = getMeasureCtx();
  if (ctx) {
    const windowEl = grid.value?.querySelector('.window');
    const family = windowEl ? getComputedStyle(windowEl).fontFamily || 'sans-serif' : 'sans-serif';
    ctx.font = `${sizePx}px ${family}`;
    return ctx.measureText(text.slice(0, 512)).width;
  }
  return measureTextWidth(text, sizePx);
}
const autoWidths = computed(() => {
  // Windowed grids stream only a small row slice; their parent supplies initial widths.
  if (props.nextFilled || !props.rows || !props.columns) return [] as (number | undefined)[];
  const needsFit = Array.from({ length: Math.min(props.columns, AUTO_FIT_COLUMNS) }, (_, i) => {
    const w = props.widths?.[i];
    return w == null || !Number.isFinite(w) || w <= 0;
  }).some(Boolean);
  if (!needsFit) return [] as (number | undefined)[];
  const result: (number | undefined)[] = [];
  const limit = Math.min(props.columns, AUTO_FIT_COLUMNS);
  for (let c = 1; c <= limit; c++) {
    const w = props.widths?.[c - 1];
    if (w != null && Number.isFinite(w) && w > 0) continue;
    result[c - 1] = autoFitColumn(props.cell, props.rows, c, props.columnLabel(c), {
      maxRows: AUTO_FIT_ROWS,
      min: MIN_AUTO_COLUMN_WIDTH,
      max: MAX_AUTO_COLUMN_WIDTH,
      empty: 120,
      fontSize: 13,
      measure: (text) => measureWithFont(text, 13),
    });
  }
  return result;
});
const edges = computed(() => {
  const offsets = [props.rail + Math.max(52, Math.ceil(String(lastRow.value).length * fontSize.value * 0.68) + 16)];
  for (let c = 1; c <= lastColumn.value; c++) {
    const fileWidth = props.widths?.[c - 1];
    const base = fileWidth != null && Number.isFinite(fileWidth) && fileWidth > 0 ? fileWidth : (autoWidths.value[c - 1] ?? 120);
    const initial = base * scale.value;
    offsets.push(offsets[c - 1]! + clamp(Math.round(sizes.value[c] ?? initial), 44, 1200));
  }
  return offsets;
});
const start = (c: number) => {
  const past = c - 1 - lastColumn.value;
  return c < 1 ? 0 : past > 0 ? edges.value[lastColumn.value]! + past * blank.value : edges.value[c - 1]!;
};
const fullWidth = computed(() =>
  Math.max(
    edges.value[lastColumn.value]!,
    ...(props.floats ?? []).map((f) => Math.round(start(f.column) + (f.x + f.width) * scale.value) + 16),
  ),
);
const size = (c: number) => edges.value[c]! - start(c);
const horizontal = computed(() => {
  const offset = clamp(left.value, 0, fullWidth.value - width.value);
  const fixed = Math.min(props.columns, clamp(props.frozenColumns, 0, columnAt(edges.value, width.value - 56) - 1));
  const cols = Array.from({ length: fixed + 1 }, (_, i) => i);
  const first = Math.max(fixed + 1, columnAt(edges.value, offset + edges.value[fixed]!) - 1);
  const last = Math.min(lastColumn.value, columnAt(edges.value, offset + width.value) + 1);
  for (let c = first; c <= last; c++) cols.push(c);
  return { offset, fixed, cols };
});
watch(
  () => [vertical.value.rows, horizontal.value.cols] as const,
  ([r, c]) => emit('viewport', r.filter(Boolean), c.filter(Boolean)),
  { immediate: true, flush: 'post' },
);
const xOf = (c: number) => start(c) - (c <= horizontal.value.fixed ? 0 : horizontal.value.offset);
const yOf = (r: number) => r * line.value - (r <= vertical.value.fixed ? 0 : vertical.value.top);
/** The parts of the grid that scroll as one, for something that lies on frozen cells too, and then all of them together. */
const panes = computed(() => {
  const [left, top, down, across] = [edges.value[0]!, line.value, vertical.value.fixed, horizontal.value.fixed];
  const right = edges.value[across]!,
    low = (down + 1) * line.value;
  const box = (x: number, y: number, x2?: number, y2?: number) => ({
    left: x + 'px',
    top: y + 'px',
    ...(x2 === undefined ? { right: 0 } : { width: x2 - x + 'px' }),
    ...(y2 === undefined ? { bottom: 0 } : { height: y2 - y + 'px' }),
    '--back': `translate(${-x}px, ${-y}px)`,
  });
  return [
    { rows: false, columns: false, box: box(right, low) },
    ...(down ? [{ rows: true, columns: false, box: box(right, top, undefined, low) }] : []),
    ...(across ? [{ rows: false, columns: true, box: box(left, low, right) }] : []),
    ...(down && across ? [{ rows: true, columns: true, box: box(left, top, right, low) }] : []),
    { rows: false, columns: false, over: true, box: box(left, top) },
  ];
});
/** How things on the cells are placed in one of these parts. */
const paper = ({ rows, columns, over }: { rows: boolean; columns: boolean; over?: boolean }) => ({
  pane: { rows, columns, over },
  left: over ? xOf : (c: number) => start(c) - (columns ? 0 : horizontal.value.offset),
  top: over ? yOf : (r: number) => r * line.value - (rows ? 0 : vertical.value.top),
  wide: (c: number) => start(c + 1) - start(c),
  line: line.value,
  cellAt,
  scale: scale.value,
  fixed: { rows: vertical.value.fixed, columns: horizontal.value.fixed },
  width: width.value,
  height: height.value,
});
/** The empty paper below the last row has its lines where the columns end. */
const lines = computed(() => {
  const stops = horizontal.value.cols.map((c) => xOf(c) + size(c)).sort((a, b) => a - b);
  const line = (x: number) => `transparent ${x - 1}px, var(--line) ${x - 1}px ${x}px, transparent ${x}px`;
  return `linear-gradient(to right, transparent 0, ${stops.map(line).join(', ')})`;
});
const visibleCells = computed(() => {
  const map = new Map<string, { raw: string; text: string; overflowed: boolean }>();
  const px = fontSize.value;
  const ctx = getMeasureCtx();
  let hashWidth: number | undefined;
  let measure: (text: string) => number;
  if (ctx) {
    const windowEl = grid.value?.querySelector('.window');
    const style = windowEl ? getComputedStyle(windowEl) : undefined;
    const family = style?.fontFamily || 'sans-serif';
    const renderedPx = style?.fontSize ? parseFloat(style.fontSize) || px : px;
    ctx.font = `${renderedPx}px ${family}`;
    hashWidth = ctx.measureText('#').width;
    measure = (text: string) => ctx.measureText(text.slice(0, 512)).width;
  } else {
    measure = (text: string) => measureTextWidth(text, px);
  }
  for (const r of vertical.value.rows) {
    if (!r) continue;
    for (const c of horizontal.value.cols) {
      if (!c) continue;
      const raw = props.cell(r, c);
      const formatted = formatCellOverflow(raw, size(c), px, { measure, hashWidth });
      map.set(r + ',' + c, { raw, text: formatted.text, overflowed: formatted.overflowed });
    }
  }
  return map;
});
const cellState = (r: number, c: number) => visibleCells.value.get(r + ',' + c) ?? { raw: '', text: '', overflowed: false };
function measure() {
  const el = grid.value;
  if (!el) return;
  width.value = el.clientWidth || width.value;
  height.value = el.clientHeight || height.value;
  top.value = el.scrollTop;
  left.value = el.scrollLeft;
}
let observer: ResizeObserver | undefined;
onMounted(() => {
  measure();
  if (typeof ResizeObserver !== 'undefined') {
    observer = new ResizeObserver(measure);
    observer.observe(grid.value!);
  }
  reveal();
});
onBeforeUnmount(() => observer?.disconnect());
const populated = computed(() => lastRow.value > 0 && lastColumn.value > 0);
const point = (r: number, c: number) => ({ r: clamp(r, 1, lastRow.value), c: clamp(c, 1, lastColumn.value) });
const anchor = ref(point(1, 1)),
  active = ref(point(1, 1));
const mode = ref<'cells' | 'rows' | 'columns' | 'all'>('cells');
/** The last row and column of a whole column, row or sheet. */
const end = computed(() => ({ r: Math.max(1, props.rows), c: Math.max(1, props.columns) }));
const region = computed<GridRange>(() => {
  const allRows = mode.value === 'all' || mode.value === 'columns';
  const allColumns = mode.value === 'all' || mode.value === 'rows';
  return {
    firstRow: allRows ? 1 : Math.min(anchor.value.r, active.value.r),
    lastRow: allRows ? end.value.r : Math.max(anchor.value.r, active.value.r),
    firstColumn: allColumns ? 1 : Math.min(anchor.value.c, active.value.c),
    lastColumn: allColumns ? end.value.c : Math.max(anchor.value.c, active.value.c),
  };
});
function same(a: GridRange | undefined, b: GridRange) {
  return (
    a?.firstRow === b.firstRow && a.lastRow === b.lastRow && a.firstColumn === b.firstColumn && a.lastColumn === b.lastColumn
  );
}
const address = (r: number, c: number) => props.columnLabel(c) + props.rowLabel(r);
const currentId = computed(() => {
  const { r, c } = active.value;
  return populated.value && vertical.value.rows.includes(r) && horizontal.value.cols.includes(c) ? cellId(r, c) : undefined;
});
const cellId = (r: number, c: number) => id + '-' + r + '-' + c;
const notice = ref('');
const description = computed(() => {
  if (!populated.value) return 'No cells';
  const { firstRow, lastRow, firstColumn, lastColumn } = region.value;
  const count = (lastRow - firstRow + 1) * (lastColumn - firstColumn + 1);
  const p = active.value;
  return address(p.r, p.c) + (count === 1 ? ', 1 cell selected' : ', ' + count.toLocaleString() + ' cells selected');
});
function selected(r: number, c: number) {
  const area = region.value;
  if (!r && !c)
    return (
      populated.value &&
      area.firstRow === 1 &&
      area.firstColumn === 1 &&
      area.lastRow === end.value.r &&
      area.lastColumn === end.value.c
    );
  return (
    populated.value &&
    (r === 0 || (r >= area.firstRow && r <= area.lastRow)) &&
    (c === 0 || (c >= area.firstColumn && c <= area.lastColumn))
  );
}
/** The cell under the corner of something that lies on the grid, also past the last row or column. */
function cellAt(x: number, y: number): Spot {
  const right = Math.max(edges.value[0]!, x),
    low = Math.max(line.value, y);
  const over =
    right + (right < edges.value[horizontal.value.fixed]! ? 0 : horizontal.value.offset) - edges.value[lastColumn.value]!;
  const c =
    over < 0
      ? Math.max(1, columnAt(edges.value, over + edges.value[lastColumn.value]!))
      : lastColumn.value + 1 + Math.floor(over / blank.value);
  const above = low < (vertical.value.fixed + 1) * line.value ? 0 : vertical.value.top;
  const r = Math.max(1, Math.floor((low + above) / line.value));
  return {
    row: r,
    column: c,
    x: Math.max(0, Math.round((right - xOf(c)) / scale.value)),
    y: Math.max(0, Math.round((low - yOf(r)) / scale.value)),
  };
}
/** Scrolls until something of this size at a cell is in view, or as much of it as fits. */
function bring(row: number, column: number, wide: number, high: number) {
  const el = grid.value;
  if (!el || !populated.value) return;
  measure();
  const [r, c] = [row, column];
  const v = vertical.value,
    h = horizontal.value;
  const x = xOf(c),
    y = yOf(r);
  const across =
      Math.max(0, Math.min(x - edges.value[h.fixed]!, x + wide * scale.value - width.value + 12)) +
      Math.min(0, x - edges.value[h.fixed]!),
    down =
      Math.max(0, Math.min(y - (v.fixed + 1) * line.value, y + high * scale.value - height.value + 12)) +
      Math.min(0, y - (v.fixed + 1) * line.value);
  if (across) el.scrollLeft = Math.max(0, Math.round(h.offset + across));
  if (down) el.scrollTop = Math.max(0, Math.round((v.top + down) / v.ratio));
  measure();
}
const visible = useVisible();
function focus() {
  if (!visible.value || (modals.open && !grid.value?.closest('[role="dialog"]'))) return;
  grid.value?.focus({ preventScroll: true });
}
function reveal() {
  measure();
  const el = grid.value;
  if (!el || !populated.value) return;
  const { r, c } = active.value;
  const v = vertical.value,
    h = horizontal.value;
  if (r > v.fixed) {
    const offset = clamp(v.top, (r + 1) * line.value - height.value, (r - 1 - v.fixed) * line.value);
    el.scrollTop = Math.max(0, Math.round(offset / v.ratio));
  }
  if (c > h.fixed) {
    const limit = start(c) - edges.value[h.fixed]!;
    el.scrollLeft = Math.max(0, Math.min(limit, Math.max(h.offset, edges.value[c]! - width.value)));
  }
  measure();
}
function select(row: number, column: number, extend = false) {
  if (!populated.value) return;
  const nextMode = row ? (column ? 'cells' : 'rows') : column ? 'columns' : 'all';
  const to = point(row || active.value.r, column || active.value.c);
  if (!extend) anchor.value = to;
  active.value = to;
  mode.value = nextMode;
  notice.value = '';
  if (!same(selection.value, region.value)) selection.value = region.value;
  reveal();
}
watch(
  selection,
  (area) => {
    if (!area || same(area, region.value)) return;
    anchor.value = point(area.firstRow, area.firstColumn);
    active.value = point(area.lastRow, area.lastColumn);
    mode.value = 'cells';
    void nextTick(reveal);
  },
  { immediate: true },
);
watch(
  () => [props.rows, props.columns, lastRow.value, lastColumn.value],
  () => {
    anchor.value = point(anchor.value.r, anchor.value.c);
    active.value = point(active.value.r, active.value.c);
    if (populated.value && !same(selection.value, region.value)) selection.value = region.value;
    void nextTick(reveal);
  },
);
watch(
  () => [props.zoom, props.widths],
  () => {
    sizes.value = {};
    void nextTick(reveal);
  },
);
async function copy() {
  if (!populated.value) return false;
  const text = gridText(region.value, props.cell);
  if (text === null) {
    notice.value = 'Select fewer cells and copy again.';
    return false;
  }
  const ok = await copyText(text).catch(() => false);
  notice.value = ok ? 'Copied' : 'Could not copy. Check clipboard access and try again.';
  return ok;
}
function requestCopy() {
  const event = new Event('copy', { cancelable: true });
  emit('copy', event);
  if (!event.defaultPrevented) void copy();
}
defineExpose({ focus, select, copy, reveal, bring });
function resize(c: number, w: number) {
  sizes.value[c] = clamp(Math.round(w), 44, 1200);
}
function fit(c: number) {
  const px = fontSize.value;
  const pixels = (t: string) => measureWithFont(t, px);
  let widest = pixels(props.columnLabel(c));
  if (props.nextFilled) {
    for (const row of vertical.value.rows) if (row) widest = Math.max(widest, pixels(props.cell(row, c)));
  } else {
    for (let row = 1; row <= props.rows && widest < 1200; row++) widest = Math.max(widest, pixels(props.cell(row, c)));
  }
  resize(c, Math.ceil(widest) + 24);
}
let jumpId = 0;
async function jump(direction: string, extend: boolean) {
  const token = ++jumpId;
  const from = active.value;
  const target = await props.nextFilled?.(from.r, from.c, direction);
  if (grid.value && target && token === jumpId && active.value === from) select(target.row, target.column, extend);
}
function key(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing || !populated.value) return;
  const { key, shiftKey, altKey } = event;
  const ctrl = event.ctrlKey || event.metaKey;
  let { r, c } = active.value;
  if (key === 'ContextMenu' || (key === 'F10' && shiftKey)) {
    reveal();
    showMenu(xOf(c) + 8, yOf(r) + line.value);
  } else if (ctrl && key.toLowerCase() === 'c') requestCopy();
  else if (ctrl && key.toLowerCase() === 'a') select(0, 0);
  else if (key === ' ' && (shiftKey || ctrl)) select(ctrl ? 0 : r, shiftKey ? 0 : c);
  // Alt and Shift with an arrow belongs to the sheet, such as for groups.
  else if (altKey && shiftKey && key.startsWith('Arrow')) return;
  else if (altKey && (key === 'ArrowLeft' || key === 'ArrowRight')) {
    resize(c, size(c) + (key === 'ArrowLeft' ? -16 : 16));
    reveal();
  } else {
    // Alt with an arrow up or down belongs to what is in the cell, such as a list.
    const dr = altKey ? 0 : key === 'ArrowUp' ? -1 : key === 'ArrowDown' ? 1 : 0;
    const dc = key === 'ArrowLeft' ? -1 : key === 'ArrowRight' ? 1 : 0;
    if (dr || dc) {
      if (ctrl && props.nextFilled) {
        event.preventDefault();
        event.stopPropagation();
        void jump(key.slice(5).toLowerCase(), shiftKey);
        return;
      }
      const filled = props.cell(r, c) !== '';
      let inside: boolean | undefined;
      const most = ctrl ? { r: Math.max(r, end.value.r), c: Math.max(c, end.value.c) } : point(Infinity, Infinity);
      do {
        const next = { r: clamp(r + dr, 1, most.r), c: clamp(c + dc, 1, most.c) };
        if (next.r === r && next.c === c) break;
        const here = !ctrl || props.cell(next.r, next.c) !== '';
        // From inside a filled block to its end, and otherwise to the next filled cell.
        inside ??= ctrl && filled && here;
        if (inside && !here) break;
        r = next.r;
        c = next.c;
        if (here && !inside) break;
      } while (ctrl);
    } else if (key === 'Home' || key === 'End') {
      c = key === 'Home' ? 1 : c > end.value.c ? lastColumn.value : end.value.c;
      if (ctrl) {
        r = key === 'Home' ? 1 : end.value.r;
        if (key === 'End') c = end.value.c;
        // A frozen cell is already visible even when the rest of the sheet is at the far end.
        if (key === 'Home' && grid.value) {
          grid.value.scrollTop = 0;
          grid.value.scrollLeft = 0;
          measure();
        }
      }
    } else if (key === 'PageUp' || key === 'PageDown') {
      r += (key === 'PageUp' ? -1 : 1) * vertical.value.page;
    } else return;
    select(r, c, shiftKey);
  }
  event.preventDefault();
  event.stopPropagation();
}

const menuAt = ref<{ x: number; y: number }>();
const menuBox = ref<HTMLElement>();
const actions = computed((): WorkAction[] => [
  ...(props.menu ?? []),
  { label: 'Copy', icon: 'copy', keys: keyLabel('Mod+C'), divide: true, run: requestCopy },
  {
    label: props.nextFilled ? 'Fit column to loaded rows' : 'Fit column to content',
    icon: 'spread-x',
    run: () => fit(active.value.c),
  },
  {
    label: 'Select row',
    icon: 'edge-middle',
    keys: keyLabel('Shift+Space'),
    divide: true,
    run: () => select(active.value.r, 0),
  },
  // A Mac keeps Control and Space, and Command and Space, for itself.
  {
    label: 'Select column',
    icon: 'edge-centre',
    ...(mac ? {} : { keys: 'Ctrl+Space' }),
    run: () => select(0, active.value.c),
  },
  { label: 'Select all', icon: 'grid', keys: keyLabel('Mod+A'), run: () => select(0, 0) },
]);
async function showMenu(x: number, y: number) {
  if (!populated.value) return;
  menuAt.value = { x, y };
  await nextTick();
  if (!visible.value) {
    menuAt.value = undefined;
    return;
  }
  const el = menuBox.value;
  if (!el) return;
  menuAt.value = { x: clamp(x, 0, width.value - el.offsetWidth), y: clamp(y, 0, height.value - el.offsetHeight) };
  el.querySelector('button')?.focus({ preventScroll: true });
}
function context(e: MouseEvent, r: number, c: number) {
  if (!selected(r, c) || !r || !c) select(r, c);
  const rect = grid.value!.getBoundingClientRect();
  void showMenu(e.clientX - rect.left, e.clientY - rect.top);
}
function closeMenu() {
  menuAt.value = undefined;
  focus();
}
function menuKey(event: KeyboardEvent) {
  const buttons = Array.from(menuBox.value!.querySelectorAll('button'));
  const index = buttons.findIndex((b) => b === document.activeElement);
  if (event.key === 'Tab') {
    closeMenu();
    return;
  }
  if (event.key === 'Escape') closeMenu();
  else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    buttons[(index + (event.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length]?.focus();
  } else if (event.key === 'Home') buttons[0]?.focus();
  else if (event.key === 'End') buttons.at(-1)?.focus();
  else return;
  event.preventDefault();
}

let drag: { column: number; start: number; width: number } | undefined;
let filling = false;
/** The line that is being dragged, and the last row or column before it. */
const freezing = ref<{ rows: boolean; at: number }>();
function startFreeze(e: PointerEvent, rows: boolean) {
  if (e.button !== 0) return;
  freezing.value = { rows, at: rows ? vertical.value.fixed : horizontal.value.fixed };
  (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
}
function moveFreeze(e: PointerEvent) {
  const now = freezing.value;
  if (!now || !e.buttons) return;
  const box = grid.value!.getBoundingClientRect();
  if (now.rows) {
    const y = e.clientY - box.top;
    const past = y < (vertical.value.fixed + 1) * line.value ? 0 : vertical.value.top;
    // At least three rows below the line keep scrolling.
    now.at = clamp(Math.round((y + past) / line.value) - 1, 0, Math.min(props.rows, Math.floor(height.value / line.value) - 4));
  } else {
    const x = e.clientX - box.left;
    const at = x + (x < edges.value[horizontal.value.fixed]! ? 0 : horizontal.value.offset);
    const c = columnAt(edges.value, at);
    const near = at - start(c) < size(c) / 2 ? c - 1 : c;
    now.at = clamp(near, 0, Math.max(0, columnAt(edges.value, width.value - 120) - 1));
  }
}
function endFreeze() {
  const now = freezing.value;
  freezing.value = undefined;
  if (!now || now.at === (now.rows ? vertical.value.fixed : horizontal.value.fixed)) return;
  emit('freeze', now.rows ? now.at : props.frozenRows, now.rows ? props.frozenColumns : now.at);
}
const freezeLine = (rows: boolean) => {
  const at = freezing.value?.rows === rows ? freezing.value.at : undefined;
  return rows
    ? { top: (at === undefined ? (vertical.value.fixed + 1) * line.value : yOf(at) + line.value) - 4 + 'px' }
    : { left: (at === undefined ? edges.value[horizontal.value.fixed]! : xOf(at) + size(at)) + 'px' };
};
function startFill(e: PointerEvent) {
  if (e.button !== 0) return;
  focus();
  filling = true;
  drag = { column: 0, start: e.clientX, width: 0 };
  grid.value?.setPointerCapture?.(e.pointerId);
}
function up() {
  drag = undefined;
  if (filling && region.value.lastRow > anchor.value.r) emit('fill');
  filling = false;
}
/** A finger scrolls the sheet. Only a tap, which ends in a click, selects a cell. */
let tapped = false;
function down(e: PointerEvent, r: number, c: number, resizeColumn = false) {
  tapped = e.pointerType === 'touch' && !resizeColumn;
  if (e.button !== 0 || !populated.value || e.pointerType === 'touch') return;
  e.preventDefault();
  menuAt.value = undefined;
  focus();
  if (!resizeColumn) select(r, c, e.shiftKey);
  drag = { column: resizeColumn ? c : 0, start: e.clientX, width: size(c) };
  const target = resizeColumn ? (e.currentTarget as HTMLElement) : grid.value;
  target?.setPointerCapture?.(e.pointerId);
}
function move(e: PointerEvent) {
  if (!drag || !e.buttons) return;
  if (drag.column) {
    resize(drag.column, drag.width + e.clientX - drag.start);
    return;
  }
  const rect = grid.value!.getBoundingClientRect();
  const x = e.clientX - rect.left,
    y = e.clientY - rect.top;
  const col = columnAt(edges.value, x + (x >= edges.value[horizontal.value.fixed]! ? horizontal.value.offset : 0));
  const row = Math.floor((y + (y >= (vertical.value.fixed + 1) * line.value ? vertical.value.top : 0)) / line.value);
  const r = mode.value === 'columns' || mode.value === 'all' ? 0 : Math.max(1, row);
  const c = mode.value === 'rows' || mode.value === 'all' ? 0 : Math.max(1, col);
  if (filling) select(Math.max(anchor.value.r, r), anchor.value.c, true);
  else select(r, c, true);
}
</script>

<template>
  <div
    ref="grid"
    role="grid"
    class="work-grid scroll"
    tabindex="0"
    :aria-readonly="!editable"
    aria-multiselectable="true"
    :aria-label="label"
    :aria-rowcount="lastRow + 1"
    :aria-colcount="lastColumn + 1"
    :aria-activedescendant="currentId"
    :aria-describedby="id + '-help'"
    @scroll="measure"
    @keydown="key"
    @pointermove="move"
    @lostpointercapture="
      drag = undefined;
      filling = false;
    "
    @pointerup="up"
    @focusout="!grid?.contains($event.relatedTarget as Node | null) && (menuAt = undefined)"
  >
    <div role="presentation" :style="{ width: fullWidth + 'px', height: vertical.track + 'px' }">
      <div
        role="presentation"
        class="window"
        :style="{
          width: width + 'px',
          height: height + 'px',
          fontSize: fontSize + 'px',
          '--line-height': line + 'px',
          '--offset': (-vertical.top % line) + 'px',
          '--end': edges[lastColumn]! - horizontal.offset + 'px',
          '--empty': blank + 'px',
          '--edges': lines,
        }"
      >
        <div
          v-for="r in vertical.rows"
          :key="r"
          role="row"
          :aria-rowindex="r + 1"
          class="grid-row"
          :class="{ fixed: r <= vertical.fixed, seam: r === vertical.fixed && r !== 0 }"
          :style="{ top: yOf(r) + 'px', height: line + 'px' }"
        >
          <div
            v-for="c in horizontal.cols"
            :key="c"
            :id="cellId(r, c)"
            :role="!r ? 'columnheader' : !c ? 'rowheader' : 'gridcell'"
            :aria-colindex="c + 1"
            :aria-selected="selected(r, c)"
            :aria-label="!r && !c ? 'Select all' : r && c && cellState(r, c).overflowed ? cellState(r, c).raw : undefined"
            :title="r && c && cellState(r, c).overflowed ? cellState(r, c).raw : undefined"
            class="cell"
            :class="{
              fixed: c <= horizontal.fixed,
              seam: c === horizontal.fixed && c !== 0,
              heading: !r || !c,
              'row-heading': r > 0 && !c,
              overflow: r > 0 && c > 0 && cellState(r, c).overflowed,
              current: r === active.r && c === active.c,
            }"
            :style="{ left: xOf(c) + 'px', width: size(c) + 'px' }"
            @pointerdown="down($event, r, c)"
            @click="tapped && populated && (focus(), select(r, c))"
            @contextmenu.prevent="context($event, r, c)"
          >
            <template v-if="!r && c">
              <slot name="rail" :row="0" :column="c" /><span class="clip heading-text">{{ columnLabel(c) }}</span>
              <span class="handle" aria-hidden="true" @pointerdown.stop="down($event, r, c, true)" @dblclick.stop="fit(c)"></span>
            </template>
            <template v-else-if="r && !c"
              ><span v-if="rail" class="rail" :style="{ width: rail + 'px' }"><slot name="rail" :row="r" :column="0" /></span
              ><span class="clip heading-text">{{ rowLabel(r) }}</span></template
            >
            <template v-else-if="r && c">
              <slot
                v-if="$slots.cell"
                name="cell"
                :row="r"
                :column="c"
                :text="cellState(r, c).text"
                :raw="cellState(r, c).raw"
                :overflowed="cellState(r, c).overflowed"
              />
              <span v-else-if="cellState(r, c).overflowed" class="hash-overflow">{{ cellState(r, c).text }}</span>
              <span v-else class="clip">{{ cellState(r, c).text }}</span>
              <span
                v-if="editable && active.r === r && active.c === c && anchor.r === r && anchor.c === c"
                class="fill-corner"
                aria-hidden="true"
                title="Drag down to fill"
                @pointerdown.stop.prevent="startFill"
              ></span>
            </template>
            <span v-else class="corner"></span>
          </div>
        </div>
        <template v-if="$slots.pane && populated">
          <div
            v-for="p in panes"
            :key="[p.rows, p.columns, p.over].join()"
            class="floats pane"
            role="presentation"
            :style="p.box"
          >
            <div role="presentation"><slot name="pane" :paper="paper(p)" :start="start" /></div>
          </div>
        </template>
        <div
          v-if="$slots.float && populated"
          class="floats"
          role="presentation"
          :style="{
            left: edges[horizontal.fixed] + 'px',
            top: (vertical.fixed + 1) * line + 'px',
          }"
        >
          <div
            role="presentation"
            :style="{ transform: `translate(${-edges[horizontal.fixed]!}px, ${-(vertical.fixed + 1) * line}px)` }"
          >
            <slot name="float" :left="xOf" :top="yOf" :cell-at="cellAt" :scale="scale" />
          </div>
        </div>
        <template v-if="freezable && populated">
          <div
            v-for="rows in [true, false]"
            :key="String(rows)"
            aria-hidden="true"
            class="freeze-line"
            :class="{ rows, moving: freezing?.rows === rows }"
            :style="freezeLine(rows)"
            :title="rows ? 'Drag down to freeze rows' : 'Drag right to freeze columns'"
            @pointerdown.stop.prevent="startFreeze($event, rows)"
            @pointermove.stop="moveFreeze"
            @pointerup.stop="endFreeze"
            @lostpointercapture.stop="freezing = undefined"
          />
        </template>
        <div
          v-if="menuAt"
          ref="menuBox"
          role="menu"
          aria-label="Selection"
          class="grid-menu"
          :style="{ left: menuAt.x + 'px', top: menuAt.y + 'px' }"
          @keydown.stop="menuKey"
        >
          <template v-for="(item, i) in actions" :key="item.label">
            <hr v-if="item.divide && i" />
            <button
              role="menuitem"
              type="button"
              tabindex="-1"
              :aria-label="item.label"
              :aria-describedby="item.keys ? `${id}-key-${i}` : undefined"
              @click="
                closeMenu();
                item.run();
              "
            >
              <span class="mark"><AppIcon v-if="item.icon" :name="item.icon" :size="18" /></span>
              <span class="words">{{ item.label }}</span>
              <kbd v-if="item.keys" :id="`${id}-key-${i}`">{{ item.keys }}</kbd>
            </button>
          </template>
        </div>
        <span :id="id + '-help'" class="sr"
          >Arrows move. Hold Shift to select. Shift and Space selects a row, Control and Space a column. Alt and left or right
          changes the column width. Shift and F10 opens the menu.</span
        >
        <span role="status" class="sr">{{ notice || description }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.fill-corner {
  position: absolute;
  right: 0;
  bottom: 0;
  width: 10px;
  height: 10px;
  cursor: crosshair;
  background: var(--action);
  border: 1px solid var(--panel);
  touch-action: none;
}
.work-grid {
  height: 100%;
  min-height: 0;
  min-width: 0;
  isolation: isolate;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
  font-variant-numeric: tabular-nums;
  overflow-anchor: none;
}
.work-grid:focus-visible {
  outline-offset: -2px;
}
.window {
  background-image:
    linear-gradient(to bottom, transparent calc(100% - 1px), var(--line) 0), var(--edges),
    repeating-linear-gradient(to right, transparent 0 calc(var(--empty) - 1px), var(--line) 0 var(--empty));
  background-size:
    100% var(--line-height),
    100% 100%,
    100% 100%;
  background-position:
    0 var(--offset),
    0 0,
    var(--end) 0;
  background-repeat: repeat, no-repeat, no-repeat;
  position: sticky;
  top: 0;
  left: 0;
  overflow: hidden;
}
.grid-row,
.cell {
  position: absolute;
  left: 0;
  top: 0;
  width: 100%;
}
.grid-row {
  z-index: 0;
}
/* What lies on the cells is cut off where rows and columns are frozen. */
.floats {
  position: absolute;
  right: 0;
  bottom: 0;
  z-index: 0;
  overflow: hidden;
  pointer-events: none;
}
/* Above the cells that are frozen. Nothing in here can be scrolled by moving to it with the keyboard. */
.pane {
  z-index: 1;
  overflow: clip;
}
.pane > div {
  transform: var(--back);
}
/* Only the part beside the headings takes the pointer, so that no cell is covered. */
.freeze-line {
  position: absolute;
  z-index: 2;
  top: 0;
  width: 6px;
  height: var(--line-height);
  cursor: col-resize;
  touch-action: none;
}
.freeze-line.rows {
  left: 0;
  width: 44px;
  height: 6px;
  cursor: row-resize;
}
.freeze-line:hover,
.freeze-line.moving {
  background: var(--action);
}
.freeze-line.moving {
  height: 100%;
  width: 3px;
}
.freeze-line.rows.moving {
  height: 3px;
  width: 100%;
}
.fixed {
  z-index: 1;
}
.cell {
  display: flex;
  align-items: center;
  box-sizing: border-box;
  height: 100%;
  padding: 0 8px;
  overflow: hidden;
  color: var(--ink);
  background: var(--panel);
  border-right: 1px solid var(--line);
  border-bottom: 1px solid var(--line);
}
.cell:has(.entry) {
  padding: 0;
}
.grid-row.seam .cell {
  border-bottom-color: var(--line-strong);
}
.cell.seam {
  border-right-color: var(--line-strong);
}
.heading {
  justify-content: center;
  text-align: center;
  color: var(--muted);
  background: var(--canvas);
  font-weight: 600;
  cursor: pointer;
}
.row-heading {
  padding: 0 6px;
}
.row-heading:has(.rail) {
  padding-left: 0;
}
.rail {
  position: relative;
  flex: none;
  align-self: stretch;
}
.heading-text {
  display: block;
  width: 100%;
  line-height: 1.2;
  text-align: center;
}
.hash-overflow {
  display: block;
  width: 100%;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: clip;
  text-align: right;
}
.cell.overflow :deep(.clip) {
  text-overflow: clip;
}
.cell[aria-selected='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.heading[aria-selected='true'] {
  background: var(--action);
  color: var(--on-action);
}
.cell.current {
  outline: 2px solid var(--action);
  outline-offset: -2px;
}
.corner {
  width: 12px;
  height: 12px;
  background: currentColor;
  clip-path: polygon(100% 0, 100% 100%, 0 100%);
}
.handle {
  position: absolute;
  right: 0;
  width: 8px;
  top: 0;
  bottom: 0;
  cursor: col-resize;
}
.handle:hover {
  background: var(--focus);
}
.grid-menu {
  position: absolute;
  z-index: 2;
  display: grid;
  width: max-content;
  max-height: 100%;
  max-width: 100%;
  overflow: auto;
  background: var(--raised);
  border: 1px solid var(--line-strong);
  border-radius: var(--r);
  box-shadow: var(--shadow-2);
  padding: 4px;
}
.grid-menu hr {
  width: 100%;
  margin: 4px 0;
  border: 0;
  border-top: 1px solid var(--line);
}
.grid-menu .mark {
  display: grid;
  flex: none;
  place-items: center;
  width: 20px;
}
.grid-menu .words {
  flex: 1;
}
.grid-menu kbd {
  margin-left: 16px;
  color: var(--muted);
  font: inherit;
  font-size: 12px;
}
.grid-menu button {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 32px;
  background: transparent;
  color: var(--ink);
  text-align: left;
  padding: 4px 12px 4px 8px;
  border: 0;
  border-radius: var(--r-s);
  font-size: 13px;
}
.grid-menu button:hover,
.grid-menu button:focus {
  background: var(--tint);
  color: var(--tint-ink);
  outline-offset: -2px;
}
</style>
