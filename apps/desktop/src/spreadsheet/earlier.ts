import { computed, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import { spreadsheets } from './open';
import { reason } from './read';
import type { windowEditor } from './windowEditor';

/** Why a cell can't get its earlier value. */
export type Stop =
  | 'moved'
  | 'sheet'
  | 'closed'
  | 'protected'
  | 'long'
  | 'dates'
  | 'hidden'
  | 'merged'
  | 'formula'
  | 'value'
  | 'unread'
  | 'refused';
export interface Content {
  text: string;
  formula: string | null;
}
export interface Difference {
  id: number;
  sheet: string;
  cell: string;
  /** Where the cell was, when rows or columns came or went. */
  from: string | null;
  now: Content;
  was: Content;
  stop: Stop | null;
}
export interface ComparedSheet {
  name: string;
  count: number;
  /** How many of them are listed, and how many of those can come back. */
  listed: number;
  free: number;
  /** Formulas that are the same and only have another result, and those of which only the result is left. */
  results: number;
  values: number;
  added: number;
  removed: number;
  addedRows: number[];
  removedRows: number[];
  addedColumns: number;
  removedColumns: number;
}
export interface Compared {
  name: string;
  sheets: ComparedSheet[];
  onlyNow: string[];
  onlyThen: string[];
  unread: string[];
  count: number;
  listed: number;
  /** The differences of the chosen sheet, or of all. */
  total: number;
  rows: Difference[];
  /** Whether cells of several sheets can come back together. */
  whole: boolean;
  parts?: { what: string; now: number; then: number }[];
}
export const said = ({ text, formula }: Content) => (formula ? '=' + formula : text) || '(empty)';
export const stops: Record<Stop, string> = {
  moved: 'Its formula used cells that are gone or moved too far.',
  sheet: 'Its sheet is hidden. Show the sheet first.',
  closed: 'This sheet can only be read.',
  protected: 'It is protected. Turn off protection first.',
  long: 'Its text or formula is too long.',
  dates: 'The two files count days in different ways.',
  hidden: 'It is in a hidden row or column. Show it first.',
  merged: 'It lies under merged cells.',
  formula: 'It belongs to a formula for several cells.',
  value: 'Its earlier value can’t be written into a cell here.',
  unread: 'Its earlier formula can’t be calculated in this kind of file.',
  refused: 'The rule for what may be typed into it refuses the earlier value.',
};

interface Options {
  ask: <T>(name: string, params?: Record<string, unknown>, grant?: string, others?: string[]) => Promise<T | undefined>;
  editor: ReturnType<typeof windowEditor>;
  /** The name the open sheet is shown with. */
  sheet: () => string;
  say: (message: string) => void;
}
/** Compares the open workbook with an earlier file and puts chosen cells back. Only the open workbook changes. */
export function earlierWorkbook({ ask, editor, sheet, say }: Options) {
  const file = shallowRef<OpenedFile>(),
    found = shallowRef<Compared>(),
    rows = shallowRef<Difference[]>([]),
    /** The place of a sheet in the list, or -1 for all. */
    only = ref(-1),
    chosen = ref<ReadonlySet<number>>(new Set()),
    working = ref(''),
    problem = ref('');
  let revision: number | undefined,
    turn = 0;
  /** After another change the list no longer fits the workbook. */
  const stale = computed(() => !!found.value && editor.state.value?.revision !== revision);
  const part = () => (only.value < 0 ? {} : { only: only.value });
  async function work(label: string, act: (current: () => boolean) => Promise<void>) {
    const own = ++turn;
    working.value = label;
    problem.value = '';
    try {
      await act(() => own === turn);
    } catch (e) {
      if (own === turn) problem.value = reason(e);
    } finally {
      if (own === turn) working.value = '';
    }
  }
  function take(page: Compared | undefined, more = false) {
    if (!page) throw Error('The workbook changed meanwhile. Compare again.');
    found.value = page;
    rows.value = more ? [...rows.value, ...page.rows] : page.rows;
  }
  // Where only the open sheet takes cells back, those that were chosen on another one would be refused.
  watch(
    () => !!found.value && !found.value.whole && sheet(),
    () => (chosen.value = new Set()),
  );
  const compare = () =>
    work('Comparing…', async (current) => {
      if (!file.value) return;
      found.value = undefined;
      rows.value = [];
      chosen.value = new Set();
      only.value = -1;
      revision = editor.state.value?.revision;
      const page = await ask<Compared>('change', { operation: 'earlier' }, undefined, [file.value.handle]);
      if (current()) take(page);
    });
  async function choose() {
    if (working.value) return;
    let picked: OpenedFile | undefined;
    await work('Choosing…', async () => {
      [picked] = await call('pickFiles', { many: false, kinds: ['document'], only: spreadsheets });
    });
    if (!picked) return;
    file.value = picked;
    found.value = undefined;
    if (picked.error) problem.value = 'This file could not be opened. Choose another copy.';
    else await compare();
  }
  const page = (after: number) =>
    work('Reading…', async (current) => {
      const next = await ask<Compared>('change', { operation: 'earlierPage', after, ...part() });
      if (current()) take(next, after > 0);
    });
  async function show(at: number) {
    only.value = at;
    await page(0);
  }
  /** Why this one can't be chosen, or nothing. */
  function why(d: Difference) {
    if (d.stop) return stops[d.stop];
    return found.value?.whole || d.sheet === sheet() || found.value?.sheets.length === 1
      ? ''
      : 'Open its sheet and compare again. This file takes back the cells of one sheet at a time.';
  }
  function pick(d: Difference, on: boolean) {
    const next = new Set(chosen.value);
    if (on && !why(d)) next.add(d.id);
    else next.delete(d.id);
    chosen.value = next;
  }
  /** All of the shown sheets that can come back. */
  const free = computed(() =>
    (found.value?.sheets ?? [])
      .filter(
        (s, i) =>
          (only.value < 0 || only.value === i) && (found.value!.whole || s.name === sheet() || found.value!.sheets.length === 1),
      )
      .reduce((n, s) => n + s.free, 0),
  );
  async function putBack(everything: boolean) {
    if (working.value || stale.value) return;
    const count = everything ? free.value : chosen.value.size;
    // Without a working copy only the open sheet can take its cells back.
    const here = found.value!.whole
      ? only.value
      : Math.max(
          0,
          found.value!.sheets.findIndex((s) => s.name === sheet()),
        );
    const what = everything ? { all: true, ...(here < 0 ? {} : { only: here }) } : { ids: [...chosen.value] };
    if (!count) return;
    const done = await editor.run(() => editor.update('change', { operation: 'putBack', ...what }));
    if (!done) return;
    await compare();
    say(
      `Put back ${plural(count, 'cell')}. Undo takes ${count === 1 ? 'it' : 'them all'} away again. Your files have not changed.`,
    );
  }
  return { file, found, rows, only, chosen, working, problem, stale, free, choose, compare, page, show, why, pick, putBack };
}
