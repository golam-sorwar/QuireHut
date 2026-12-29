import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import SheetPictures from '@/spreadsheet/SheetPictures.vue';
import { AppError } from '@/lib/bridge';
import { area, home, inside, pixels, spotOf, visibleIn, type Paper, type PlacedPicture } from '@/spreadsheet/pictures';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const picture = (more: Partial<PlacedPicture> = {}): PlacedPicture => ({
  id: 3,
  text: 'A map',
  state: 'shown',
  editable: true,
  key: '0-0',
  ratio: 2,
  row: 2,
  column: 1,
  top: 0,
  left: 0,
  lastRow: 5,
  lastColumn: 2,
  bottom: 1,
  right: 1,
  ...more,
});
/** Columns of 100 and rows of 20, with a heading of 50 and 20. One row and one column are frozen. */
const start = (c: number) => 50 + (c - 1) * 100;
const paper = (more: Partial<Paper> = {}): Paper => ({
  pane: { rows: false, columns: false },
  left: (c) => start(c),
  top: (r) => r * 20,
  wide: () => 100,
  line: 20,
  cellAt: (x, y) => ({
    row: Math.floor(y / 20),
    column: Math.floor((x - 50) / 100) + 1,
    x: (x - 50) % 100,
    y: y % 20,
  }),
  scale: 1,
  fixed: { rows: 0, columns: 0 },
  width: 800,
  height: 600,
  ...more,
});
const show = (p: PlacedPicture, more: Record<string, unknown> = {}) =>
  mount(SheetPictures, {
    attachTo: document.body,
    props: { pictures: [p], paper: paper(), start, of: () => 'data:image/png;base64,AA', editable: true, settled: 0, ...more },
  });
const pull = async (el: ReturnType<ReturnType<typeof show>['get']>, x: number, y: number) => {
  await el.trigger('pointerdown', { button: 0, clientX: 0, clientY: 0 });
  await el.trigger('pointermove', { clientX: x, clientY: y });
  await el.trigger('pointerup');
};
afterEach(() => {
  vi.useRealTimers();
  document.body.innerHTML = '';
});

describe('the place of a picture', () => {
  it('keeps its form in cells of another height', () => {
    const box = area(picture(), paper(), start);
    expect(box).toEqual({ x: 50, y: 40, width: 200, height: 80 });
    expect(inside(box, picture({ ratio: 1 }))).toEqual({ x: 110, y: 40, width: 80, height: 80 });
    expect(inside(box, picture({ ratio: 4 }))).toEqual({ x: 50, y: 55, width: 200, height: 50 });
    // One that begins at the side of its cells stays there.
    expect(inside(box, picture({ ratio: 1, right: 0.5 }))).toEqual({ x: 50, y: 40, width: 80, height: 80 });
  });
  it('has the same size when frozen cells do not scroll with it', () => {
    const scrolled = paper({ left: (c) => start(c) - (c > 1 ? 70 : 0), fixed: { rows: 0, columns: 1 } });
    expect(area(picture(), scrolled, start).width).toBe(200);
  });
  it('finds the cell and the part of it under a point', () => {
    expect(spotOf(175, 65, paper())).toEqual({ row: 3, column: 2, top: 0.25, left: 0.25 });
  });
  it('is used in one part of the grid and shown in every part it reaches', () => {
    const fixed = { rows: 2, columns: 1 },
      at = (rows: boolean, columns: boolean) => paper({ pane: { rows, columns }, fixed });
    const all = [at(true, true), at(true, false), at(false, true), at(false, false)];
    const logo = picture({ row: 1 });
    expect(all.map((p) => home(logo, p))).toEqual([true, false, false, false]);
    expect(all.map((p) => visibleIn(logo, p))).toEqual([true, true, true, true]);
    const below = picture({ row: 3, column: 2 });
    expect(all.map((p) => visibleIn(below, p))).toEqual([false, false, false, true]);
  });
});

describe('a picture on the sheet', () => {
  it('has its description as its name and is moved by dragging', async () => {
    const w = show(picture());
    const el = w.get('.picture');
    expect(el.attributes('aria-label')).toBe('A map');
    // A click with a trembling hand moves nothing.
    await pull(el, 2, 1);
    expect(w.emitted('change')).toBeUndefined();
    await pull(el, 120, 25);
    expect(w.emitted('change')).toEqual([[{ id: 3, at: { row: 3, column: 2, top: 0.25, left: 0.2 } }]]);
    w.unmount();
  });
  it('makes one change of several arrow keys, and resizes with Alt', async () => {
    vi.useFakeTimers();
    const w = show(picture());
    const el = w.get('.picture');
    for (const key of ['ArrowRight', 'ArrowRight', 'ArrowDown']) await el.trigger('keydown', { key });
    vi.advanceTimersByTime(400);
    expect(w.emitted('change')).toEqual([[{ id: 3, at: { row: 2, column: 1, top: 0.5, left: 0.2 } }]]);
    await w.setProps({ settled: 1 });
    await el.trigger('keydown', { key: 'ArrowRight', altKey: true });
    vi.advanceTimersByTime(400);
    const last = w.emitted('change')!.at(-1)![0] as { id: number; grow: number };
    expect(last.grow).toBeCloseTo(1 + 10 / 160);
    await el.trigger('keydown', { key: 'Enter' });
    await el.trigger('keydown', { key: 'Delete' });
    expect([w.emitted('describe'), w.emitted('remove')]).toEqual([[[3]], [[3]]]);
    w.unmount();
  });
  it('is only named when it can not be drawn, and is not changed then', async () => {
    const w = show(picture({ id: null, state: 'group', editable: false, text: '', key: undefined }));
    const el = w.get('.picture');
    expect(w.find('img').exists()).toBe(false);
    expect(el.attributes('title')).toBe('Picture without a description. These pictures are grouped. They stay in the file.');
    await pull(el, 50, 50);
    await el.trigger('keydown', { key: 'Delete' });
    expect(w.emitted('change') ?? w.emitted('remove')).toBeUndefined();
    w.unmount();
  });
  it('asks only for the pixels of pictures in view', () => {
    const w = show(picture());
    expect(w.emitted('want')).toEqual([['0-0', 160 * devicePixelRatio]]);
    w.unmount();
    const far = show(picture({ row: 500, lastRow: 503 }));
    expect(far.emitted('want')).toBeUndefined();
    far.unmount();
  });
});

it('reads pictures one after another, larger ones again, and gives up after three failures', async () => {
  const ask = vi.fn(async (_: string, p?: Record<string, unknown>) => {
    if (p?.key === 'bad') throw Error();
    return { data: p?.key === 'none' ? null : `${p?.key} ${p?.side}` };
  });
  const store = pixels(ask as never);
  store.want('a', 100);
  store.want('b', 900);
  store.want('none', 100);
  expect(store.of('a')).toBeUndefined();
  await flushPromises();
  expect([store.of('a'), store.of('b'), store.of('none')]).toEqual(['a 400', 'b 1600', null]);
  store.want('a', 300);
  store.want('none', 1600);
  await flushPromises();
  expect(ask).toHaveBeenCalledTimes(3);
  store.want('a', 700);
  await flushPromises();
  expect(store.of('a')).toBe('a 800');
  for (let i = 0; i < 5; i++) {
    store.want('bad', 100);
    await flushPromises();
  }
  expect(ask).toHaveBeenCalledTimes(7);
  expect(store.of('bad')).toBeNull();
  store.clear();
  expect(store.of('a')).toBeUndefined();
});

it('does not give a picture up when edits overtake its reads, and forgets failures once it is read', async () => {
  let revision = 0,
    fails = 0;
  // An overtaken read gives nothing, as the workbook answers it.
  const ask = vi.fn(async () => {
    if (fails) return void (fails--, revision++);
    return { data: 'pixels' };
  });
  const store = pixels(ask as never, () => ({ revision }));
  fails = 4;
  for (let i = 0; i < 5; i++) {
    store.want('a', 100);
    await flushPromises();
  }
  expect(ask).toHaveBeenCalledTimes(5);
  expect(store.of('a')).toBe('pixels');
  // Two real failures, a larger read that works, and two more failures: the picture is still asked for.
  const answers = [undefined, undefined, { data: 'large' }, undefined, undefined, { data: 'largest' }];
  ask.mockReset().mockImplementation(async () => answers.shift() as never);
  for (let i = 0; i < 3; i++) {
    store.want('a', 700);
    await flushPromises();
  }
  expect(store.of('a')).toBe('large');
  for (let i = 0; i < 3; i++) {
    store.want('a', 1500);
    await flushPromises();
  }
  expect(ask).toHaveBeenCalledTimes(6);
  expect(store.of('a')).toBe('largest');
});

it('a chosen picture goes into the selected cell by its handle and can be described', async () => {
  let pictures: unknown[] = [],
    revision = 0;
  call
    .mockReset()
    .mockImplementation(async (name: string, args: { kind: string; params: Record<string, unknown>; handles: string[] }) => {
      if (name === 'pickFiles') return [{ handle: 'photo', name: 'me.jpg' }];
      const { kind, params } = args,
        { version } = params;
      if (['table.open', 'table.preview'].includes(kind))
        return {
          version,
          rows: 6,
          columns: 3,
          name: 'List',
          heading: 0,
          sourceColumns: [1, 2, 4],
          book: { sheets: [{ name: 'List' }], notices: [] },
          widths: [100, 100, 100],
          notices: [],
          looks: [],
        };
      if (kind === 'table.change') {
        const step = params.step as { row?: number; column?: number; text?: string };
        pictures = [picture({ id: 1, row: 1, lastRow: 1, lastColumn: 1, text: step.text ?? '' })];
        const photo = step.row ? { photo: { cleaned: true, reduced: false } } : {};
        const sheet = { rows: 6, heading: 0, changes: 1, canUndo: true, canRedo: false, dirty: true, changedSheets: ['List'] };
        return { version, revision: ++revision, ...sheet, ...photo };
      }
      if (kind === 'table.cell') return { version, source: 1, cell: { text: '', formula: null } };
      if (kind === 'table.picture') return { version, data: 'data:image/png;base64,AA' };
      if (kind === 'table.window') {
        const data = (params.rows as number[]).map((r) => ({ row: r, source: r, values: ['', '', ''], styles: [] }));
        return { version, data, ...(params.charts ? { charts: [], pictures, morePictures: 2 } : {}) };
      }
      return { version };
    });
  const file = { name: 'List.xlsx', bytes: 9000, handle: 'one', revision: 'x', info: null, error: null };
  const w = mount(LargeWorkbook, { attachTo: document.body, props: { file: file as never } });
  await flushPromises();
  expect(w.text()).toContain('2 more pictures are on this sheet and not shown.');
  const click = async (name: string) => {
    const all = [...document.querySelectorAll<HTMLButtonElement>('button')];
    all.findLast((b) => (b.getAttribute('aria-label') ?? b.textContent?.trim()) === name)!.click();
    await flushPromises();
  };
  await click('Insert');
  await click('Picture in this cell…');
  const change = call.mock.calls.find(([, p]) => p?.kind === 'table.change')![1];
  expect(change.handles).toEqual(['one', 'photo']);
  expect(change.params).toMatchObject({ operation: 'layout', step: { op: 'picture', row: 1, column: 1 } });
  expect(w.text()).toContain('Details such as the place and the camera were left out.');
  expect(w.find('.picture img').exists()).toBe(true);
  await click('Describe the picture');
  const field = document.querySelector<HTMLTextAreaElement>('[aria-label="What the picture shows"]')!;
  field.value = ' A  harbour ';
  field.dispatchEvent(new Event('input'));
  await click('Save description');
  const steps = call.mock.calls.filter(([, p]) => p?.kind === 'table.change').map(([, p]) => p.params.step);
  expect(steps.at(-1)).toEqual({ op: 'picture', id: 1, text: 'A harbour' });
  expect(w.get('.picture[tabindex]').attributes('aria-label')).toBe('A harbour');
  // Rows in another order take their pictures along, so the places are asked for again.
  const placed = () => call.mock.calls.filter(([, p]) => p?.kind === 'table.window' && p.params.charts).length;
  const before = placed();
  await click('Data');
  await click('Sort ascending');
  expect(call.mock.calls.some(([, p]) => p?.kind === 'table.view')).toBe(true);
  expect(placed()).toBe(before + 1);
  w.unmount();
});

it('keeps the edits when one of them overtakes the slow read of a picture', async () => {
  let revision = 0,
    slow: (() => void) | undefined;
  call.mockReset().mockImplementation(async (_: string, args: { kind: string; params: Record<string, unknown> }) => {
    const { kind, params } = args,
      { version } = params;
    if (['table.open', 'table.preview'].includes(kind))
      return {
        version,
        rows: 6,
        columns: 3,
        name: 'List',
        heading: 0,
        sourceColumns: [1, 2, 3],
        book: { sheets: [{ name: 'List' }], notices: [] },
        widths: [100, 100, 100],
        notices: [],
        looks: [],
      };
    if (kind === 'sheet.draft') return params.act === 'read' ? null : true;
    if (kind === 'table.change') {
      const sheet = { rows: 6, heading: 0, changes: 1, canUndo: true, canRedo: false, dirty: true, changedSheets: ['List'] };
      return { version, revision: ++revision, ...sheet };
    }
    if (kind === 'table.cell') return { version, source: 1, cell: { text: 'Cork', formula: null } };
    if (kind === 'table.picture') {
      if (slow) return { version, data: 'data:image/png;base64,AA' };
      // The first answer waits until an edit was written, and is refused as the worker refuses it then.
      await new Promise<void>((done) => (slow = done));
      throw new AppError({ code: 'invalidRequest', detail: 'The workbook session changed. Reopen it.' });
    }
    if (kind === 'table.window') {
      const data = (params.rows as number[]).map((r) => ({ row: r, source: r, values: ['Cork', '', ''], styles: [] }));
      const pictures = [picture({ id: 1, row: 1, lastRow: 1, lastColumn: 1 })];
      return { version, data, ...(params.charts ? { charts: [], pictures } : {}) };
    }
    return { version };
  });
  const asked = (kind: string) => call.mock.calls.filter(([, p]) => p?.kind === kind).length;
  const file = { name: 'List.xlsx', bytes: 9000, handle: 'one', revision: 'x', info: null, error: null };
  const w = mount(LargeWorkbook, { attachTo: document.body, props: { file: file as never } });
  await flushPromises();
  expect(slow).toBeDefined();
  await w.get('[role=grid]').trigger('keydown', { key: 'Delete' });
  await flushPromises();
  expect(asked('table.change')).toBe(1);
  const opened = asked('table.open');
  slow!();
  await flushPromises();
  await flushPromises();
  // The file is not read again, and nobody is told that changes are lost.
  expect(asked('table.open')).toBe(opened);
  expect(w.text()).not.toContain('had to be read again');
  expect(w.text()).not.toContain('session changed');
  // The picture that came too late is asked for again.
  expect(asked('table.picture')).toBeGreaterThan(1);
  expect(w.find('.picture img').exists()).toBe(true);
  w.unmount();
});
