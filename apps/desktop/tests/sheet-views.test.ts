import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import SavedViews from '@/spreadsheet/SavedViews.vue';
import { clearedHistory, saveSettings, settings } from '@/lib/store';
import { useKept } from '@/spreadsheet/kept';
import { newName, readViews, said, same, saved, shown, type SavedView } from '@/spreadsheet/views';
import type { MenuEntry } from '@/components/work/action';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const file = { name: 'List.csv', bytes: 90, handle: 'one', revision: 'x', info: null, error: null };
let store: Record<string, unknown> | null;
beforeEach(() => {
  store = null;
  call.mockReset().mockImplementation(async (_: string, { params }: { params: { act: string; data?: typeof store } }) => {
    if (params.act === 'read') return { kept: true, data: store };
    store = params.data!;
    return true;
  });
});
const rome = [{ col: 1, op: 'equals', value: 'Rome' }];

it('does not write deleted views back while the spreadsheet stays open, and keeps those that were not deleted', async () => {
  const views = { List: [{ id: 'a', name: 'Only Rome', filters: rome, sort: [], columns: null, headings: { 1: 'City' } }] };
  const kept = async () => {
    store = { views };
    const own = useKept(file);
    await own.ready;
    expect(own.data.value).toEqual({ views });
    return own;
  };
  const turnOff = async (why?: object) => {
    const answer = call.getMockImplementation()!;
    call.mockImplementation(async (name: string, args) => {
      if (name !== 'setSettings') return answer(name, args);
      if (why) throw why;
      store = null;
    });
    await saveSettings({ keepRecents: false }, undefined, () => {});
    settings.keepRecents = true;
  };
  let own = await kept();
  store = null;
  clearedHistory.value++;
  await own.set('numbers', 'comma');
  expect(store).toEqual({ numbers: 'comma' });
  own = await kept();
  await turnOff();
  await own.set('numbers', 'comma');
  expect(store).toEqual({ numbers: 'comma' });
  // When the history can't be turned off, nothing was deleted.
  own = await kept();
  await turnOff({ code: 'inputChanged' });
  await own.set('numbers', 'comma');
  expect(store).toEqual({ views, numbers: 'comma' });
});

it('keeps a view by the columns of the file and finds them again when one is hidden', () => {
  const v = saved([{ col: 2, op: 'greater', value: '5' }], [{ col: 1, desc: true }], [1, 3], ['City', 'Amount']);
  expect(v.filters[0]!.col).toBe(3);
  expect(v.headings).toEqual({ 1: 'City', 3: 'Amount' });
  const view = { id: 'a', name: 'A', ...v };
  expect(shown(view, [1, 2, 3], ['City', 'Day', 'Amount'])).toEqual({
    filters: [{ col: 3, op: 'greater', value: '5' }],
    sort: [{ col: 1, desc: true }],
  });
  expect(shown(view, [1, 2], ['City', 'Day'])).toBeUndefined();
  expect(shown(view, [1, 2, 3], ['City', 'Day', 'Weight'])).toBeUndefined();
});
it('knows the same rows whichever rule was made first, and says rules in words', () => {
  const a = { col: 1, op: 'any', values: ['b', 'a'] },
    b = { col: 2, op: 'filled', value: '' };
  expect(same({ filters: [a, b], sort: [] }, { filters: [b, { ...a, values: ['a', 'b'] }], sort: [] })).toBe(true);
  expect(same({ filters: [a], sort: [] }, { filters: [a], sort: [{ col: 1, desc: false }] })).toBe(false);
  expect(said({ col: 1, op: 'any', values: ['a', '', 'c', 'd'] })).toBe('is a, empty, c or 1 more');
  expect(said({ col: 1, op: 'greater', value: '5' })).toBe('is more than 5');
  expect(newName(['view 1', 'North'])).toBe('View 2');
});
it('leaves damaged views of this computer out', () => {
  const good = { id: 'a', name: 'A', filters: [{ col: 1, op: 'empty' }], sort: [] };
  const bad = [null, {}, { ...good, filters: [{ col: 0, op: 'x' }] }, { ...good, sort: [{ col: 1 }] }, { ...good, name: 3 }];
  expect(readViews([...bad, good])).toEqual([good]);
  expect(readViews('x')).toEqual([]);
});

function open(props: Record<string, unknown> = {}) {
  return mount(SavedViews, {
    attachTo: document.body,
    global: { stubs: { teleport: true } },
    props: {
      sheet: 'List',
      filters: rome,
      sort: [],
      columns: [1, 2],
      headings: ['City', 'Amount'],
      kept: useKept(file),
      disabled: false,
      ready: true,
      editable: true,
      say: async () => ({ why: 'this kind of file has no place for views' }),
      change: async () => true,
      ...props,
    },
  });
}
type Wrapper = ReturnType<typeof open>;
const items = (w: Wrapper) => w.findComponent({ name: 'DropMenu' }).props('items') as MenuEntry[];
async function choose(w: Wrapper, start: string) {
  const entry = items(w).find((i) => i.label.startsWith(start))!;
  expect(entry.disabled).toBeFalsy();
  (entry as { run: () => void }).run();
  await flushPromises();
}
async function submit(w: Wrapper, name?: string) {
  if (name !== undefined) await w.get('input').setValue(name);
  await w.get('form').trigger('submit');
  await flushPromises();
}
it('saves, renames, changes and deletes a view on this computer and says where it is', async () => {
  const w = open();
  await flushPromises();
  await choose(w, 'Save this view');
  expect(w.text()).toContain('City is Rome');
  expect(w.text()).toContain('not in the file, because this kind of file has no place for views');
  await submit(w, 'North');
  const views = () => (store?.views as Record<string, SavedView[]> | undefined)?.List;
  expect(views()?.[0]).toMatchObject({ name: 'North', filters: rome, headings: { 1: 'City' } });
  await w.setProps({ filters: [{ col: 2, op: 'filled', value: '' }] });
  expect(w.text()).toContain('North, changed');
  await choose(w, 'Change “North”');
  expect(views()?.[0]!.filters[0]!.op).toBe('filled');
  await choose(w, 'Rename “North”');
  await submit(w, 'South');
  expect(views()?.[0]!.name).toBe('South');
  await choose(w, 'All rows');
  expect(w.emitted('show')?.at(-1)).toEqual([[], []]);
  await w.setProps({ filters: [] });
  await choose(w, 'South');
  expect(w.emitted('show')?.at(-1)).toEqual([[{ col: 2, op: 'filled', value: '' }], []]);
  await w.setProps({ filters: [{ col: 2, op: 'filled', value: '' }] });
  await choose(w, 'Delete “South”');
  await submit(w);
  expect(store).toEqual({});
  w.unmount();
});
it('puts a view into the workbook when it can say it, and counts those of Excel', async () => {
  const change = vi.fn().mockResolvedValue(true);
  const view = { area: [1, 1, 4, 2], filters: [{ col: 1, op: 'any', values: ['Rome'] }], sort: [] };
  const other = { id: 'b', name: 'East', filters: rome, sort: [] };
  const w = open({
    inFile: { list: [other], more: 2 },
    say: async () => ({ view }),
    change,
    filters: [{ col: 1, op: 'filled' }],
  });
  await flushPromises();
  expect(items(w).find((i) => i.label === '2 more views open only in Excel')?.disabled).toBe(true);
  await choose(w, 'Save this view');
  expect(w.text()).toContain('Kept in the workbook');
  await w.get('input').setValue('east');
  expect(w.text()).toContain('Another view of this sheet has this name');
  await submit(w);
  expect(change).not.toHaveBeenCalled();
  await submit(w, 'North');
  const step = change.mock.calls[0]![0];
  expect(step).toMatchObject({ op: 'view', name: 'North', view });
  expect(step.id).toMatch(/^\{[0-9A-F]{8}(-[0-9A-F]{4}){3}-[0-9A-F]{12}\}$/);
  expect(store).toBeNull();
  w.unmount();
});
it('stays on its view while the workbook is read again', async () => {
  const own = { id: 'b', name: 'East', filters: rome, sort: [] };
  const w = open({ inFile: { list: [own], more: 0 } });
  await flushPromises();
  await w.setProps({ ready: false, filters: [] });
  await w.setProps({ ready: true, filters: [{ col: 1, op: 'filled' }] });
  expect(w.text()).toContain('East, changed');
  w.unmount();
});
it('does not take over rules that the workbook can’t say into a view of the workbook', async () => {
  const change = vi.fn().mockResolvedValue(true);
  const own = { id: 'b', name: 'East', filters: rome, sort: [] };
  const w = open({ inFile: { list: [own], more: 0 }, change });
  await flushPromises();
  await w.setProps({ filters: [{ col: 1, op: 'duplicate' }] });
  await choose(w, 'Change “East”');
  expect(change).not.toHaveBeenCalled();
  expect(String(w.emitted('failed')?.[0]?.[0])).toContain('Save it as a new view instead');
  w.unmount();
});
