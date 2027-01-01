import { computed, nextTick, ref, shallowReactive, shallowRef, type Ref } from 'vue';
import type { Spot } from '@/components/grid/grid';
import type WorkGrid from '@/components/grid/WorkGrid.vue';
import { call } from '@/lib/bridge';
import type { State, windowEditor } from './windowEditor';

/** A picture on the sheet. Rows and columns are those of the grid, counted from 1. */
export interface SheetPicture {
  id: number | null;
  /** What it shows, in words. */
  text: string;
  /** Only the first kind can be drawn. The others stay in the file. */
  state: 'shown' | 'other' | 'linked' | 'group';
  editable: boolean;
  /** Names its pixels. */
  key?: string;
  /** Width divided by height, as in Excel. The rows of the grid can have another height. */
  ratio?: number;
  /** Degrees, and whether it is mirrored across and down. */
  turn?: number;
  flip?: [boolean, boolean];
  /** Its corners, and how far into their cells they are, from 0 to 1. Nothing when all of its cells are hidden. */
  row?: number;
  column?: number;
  top: number;
  left: number;
  lastRow: number;
  lastColumn: number;
  bottom: number;
  right: number;
}
export type PlacedPicture = SheetPicture & { row: number; column: number };
/** A part of the grid that scrolls as one. */
export interface Pane {
  /** Whether it holds the frozen rows and the frozen columns. */
  rows: boolean;
  columns: boolean;
  /** Everything together, for what must not be cut off. */
  over?: boolean;
}
/** What the grid tells about itself, so that something can be drawn over several cells. */
export interface Paper {
  pane: Pane;
  left: (column: number) => number;
  top: (row: number) => number;
  /** The width of a column and the height of every row on the screen. */
  wide: (column: number) => number;
  line: number;
  cellAt: (x: number, y: number) => Spot;
  scale: number;
  fixed: { rows: number; columns: number };
  width: number;
  height: number;
}
export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}
/** The cells that a picture lies on. Frozen cells don't scroll, so the size never comes from places on the screen. */
export function area(p: PlacedPicture, on: Paper, start: (column: number) => number): Box {
  const across = (column: number, part: number) => start(column) + part * on.wide(column);
  return {
    x: on.left(p.column) + p.left * on.wide(p.column),
    y: on.top(p.row) + p.top * on.line,
    width: Math.max(1, across(p.lastColumn, p.right) - across(p.column, p.left)),
    height: Math.max(1, (p.lastRow + p.bottom - p.row - p.top) * on.line),
  };
}
/**
 * The largest box of the right form in the cells, so that nothing is stretched. Its corner stays where the file has it,
 * and a picture in the middle of its cells stays in the middle.
 */
export function inside(box: Box, p: PlacedPicture): Box {
  const ratio = p.ratio ?? box.width / box.height,
    width = Math.min(box.width, box.height * ratio),
    height = Math.min(box.height, box.width / ratio);
  const from = (before: number, after: number) => (Math.abs(before - (1 - after)) < 0.03 ? 0.5 : 0);
  return {
    x: box.x + (box.width - width) * from(p.left, p.right),
    y: box.y + (box.height - height) * from(p.top, p.bottom),
    width,
    height,
  };
}
/** Where a point is among the cells, as a part of the row and the column. */
export function spotOf(x: number, y: number, on: Paper) {
  const at = on.cellAt(x, y),
    part = (n: number) => Math.min(1, Math.max(0, n));
  return {
    row: at.row,
    column: at.column,
    top: part((at.y * on.scale) / on.line),
    left: part((at.x * on.scale) / on.wide(at.column)),
  };
}
/** Whether this part of the grid is where the picture is used. The other parts only show the rest of it. */
export const home = (p: PlacedPicture, { pane, fixed }: Paper) =>
  p.row <= fixed.rows === pane.rows && p.column <= fixed.columns === pane.columns;
export const visibleIn = (p: PlacedPicture, { pane, fixed }: Paper) =>
  (!pane.rows || p.row <= fixed.rows) && (!pane.columns || p.column <= fixed.columns);

const HELD = 60;
type Ask = <T>(name: string, params?: Record<string, unknown>) => Promise<T | undefined>;
/**
 * The pixels of the pictures in view. They are read one after another, as the workbook is read by one worker.
 * `edits` tells how far the edits of the workbook are: an answer that an edit overtook is no failure.
 */
export function pixels(ask: Ask, edits: () => { revision?: number; changing?: boolean } = () => ({})) {
  const known = shallowReactive(new Map<string, { data: string | null; side: number }>());
  const tries = new Map<string, number>();
  let waiting: { key: string; side: number }[] = [],
    busy = false,
    turn = 0;
  async function work() {
    if (busy) return;
    busy = true;
    while (waiting.length) {
      const { key, side } = waiting.shift()!,
        now = turn,
        before = edits().revision;
      let data: string | null | undefined;
      try {
        data = (await ask<{ data: string | null }>('picture', { key, side }))?.data;
      } catch {
        // The sheet may have changed meanwhile. The next look at it asks again.
      }
      if (now !== turn) continue;
      if (data === undefined) {
        // An edit during the read made its answer useless. The picture is as good as never asked for.
        const after = edits();
        if (after.changing || after.revision !== before) continue;
        const n = (tries.get(key) ?? 0) + 1;
        tries.set(key, n);
        if (n >= 3) known.set(key, { data: known.get(key)?.data ?? null, side: Infinity });
        continue;
      }
      tries.delete(key);
      known.set(key, { data, side: data === null ? Infinity : side });
      if (known.size > HELD) known.delete(known.keys().next().value!);
    }
    busy = false;
  }
  return {
    /** Nothing while it is not known, and null when it can't be shown. */
    of: (key?: string) => (key === undefined ? null : known.get(key)?.data),
    want(key: string, size: number) {
      const side = [400, 800, 1600].find((n) => n >= size) ?? 1600;
      const same = waiting.find((w) => w.key === key);
      if (same) same.side = Math.max(same.side, side);
      else if ((known.get(key)?.side ?? 0) < side) waiting.push({ key, side });
      else return;
      void work();
    },
    clear() {
      turn++;
      waiting = [];
      known.clear();
      tries.clear();
    },
  };
}

interface Options {
  ask: Ask;
  editor: ReturnType<typeof windowEditor>;
  grid: Ref<InstanceType<typeof WorkGrid> | undefined>;
  message: Ref<string>;
  error: Ref<string>;
  /** The row and the column of the file that are selected. */
  cell: () => { r: number; c: number };
}
type Step = { id: number } & Record<string, unknown>;
/** The pictures of the open sheet and what can be done with them. */
export function sheetPictures(o: Options) {
  const list = shallowRef<SheetPicture[]>([]),
    more = ref(0),
    chosen = ref<number>(),
    /** Goes up when the places are new, so that a picture that was dragged lets go of the pointer's place. */
    settled = ref(0),
    describing = ref<{ id: number; text: string }>();
  const shown = pixels(o.ask, () => ({ revision: o.editor.state.value?.revision, changing: o.editor.changing.value }));
  const placed = computed(() => list.value.filter((p): p is PlacedPicture => p.row !== undefined && p.column !== undefined));
  const note = computed(() => {
    const n = more.value;
    return n
      ? `${n.toLocaleString()} more ${n === 1 ? 'picture is' : 'pictures are'} on this sheet and not shown. They stay in the file.`
      : '';
  });
  function take(next: { pictures?: SheetPicture[]; morePictures?: number }) {
    list.value = next.pictures ?? [];
    more.value = next.morePictures ?? 0;
    if (!list.value.some((p) => p.id === chosen.value)) chosen.value = undefined;
    settled.value++;
  }
  function reset() {
    take({});
    shown.clear();
    describing.value = undefined;
  }
  /** It stays where it was let go, so nothing scrolls when it gets the keys back. */
  let quiet = false;
  /** While a change is written the grid takes no keys and loses the one that is in use. */
  async function focus(id: number) {
    await nextTick();
    const all = document.querySelectorAll<HTMLElement>(`[data-picture="${id}"][tabindex="0"]`);
    quiet = true;
    ([...all].find((el) => el.offsetParent) ?? all[0])?.focus({ preventScroll: true });
    quiet = false;
  }
  /** With the keyboard a picture can be anywhere on the sheet. */
  function near(p: PlacedPicture, width: number, height: number) {
    if (!quiet) o.grid.value?.bring(p.row, p.column, width, height);
  }
  async function change(step: Step) {
    const done = await o.editor.layout({ op: 'picture', ...step });
    // A place that was refused goes back to the one before.
    settled.value++;
    if (done && !step.gone) await focus(step.id);
    return done;
  }
  async function insert() {
    const { r: row, c: column } = o.cell();
    if (!row || !column) return;
    const before = new Set(list.value.map((p) => p.id));
    const done = await o.editor.run(
      async () => {
        const [file] = await call('pickFiles', { many: false, kinds: ['image'], only: ['png', 'jpg', 'jpeg', 'jfif'] });
        if (!file) return;
        const next = await o.editor.update('change', { operation: 'layout', step: { op: 'picture', row, column } }, [
          file.handle,
        ]);
        const made = (next as (State & { photo?: { cleaned: boolean; reduced: boolean } }) | undefined)?.photo;
        if (!made) return;
        const did = [
          ...(made.reduced ? ['It was made smaller for the workbook.'] : []),
          ...(made.cleaned ? ['Details such as the place and the camera were left out.'] : []),
        ];
        o.message.value = ['Added the picture.', ...did, 'The original picture is unchanged.'].join(' ');
      },
      false,
      true,
    );
    const added = done && placed.value.find((p) => !before.has(p.id));
    if (!added) return;
    chosen.value = added.id!;
    o.grid.value?.bring(added.row, added.column, 120, 28);
    await focus(added.id!);
  }
  async function remove(id: number) {
    await change({ id, gone: true });
    chosen.value = undefined;
    o.grid.value?.focus();
  }
  function describe(id: number) {
    const own = list.value.find((p) => p.id === id);
    if (own) describing.value = { id, text: own.text };
  }
  async function saveText(text: string) {
    const own = describing.value;
    describing.value = undefined;
    if (!own) return;
    if (text !== own.text) await change({ id: own.id, text });
    else await focus(own.id);
  }
  async function closeText() {
    const own = describing.value;
    describing.value = undefined;
    if (own) await focus(own.id);
  }
  return {
    list,
    placed,
    /** All on the sheet, also those that can't be shown. */
    count: computed(() => list.value.length + more.value),
    note,
    chosen,
    settled,
    describing,
    /** What the grid needs to be large enough: the last corner of each picture. */
    ends: computed(() =>
      placed.value.map((p) => ({ row: p.lastRow, column: p.lastColumn, x: 0, y: 0, width: p.right * 120, height: 1 })),
    ),
    of: shown.of,
    want: shown.want,
    take,
    reset,
    change,
    insert,
    remove,
    near,
    describe,
    saveText,
    closeText,
  };
}
