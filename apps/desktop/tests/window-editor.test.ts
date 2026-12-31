import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import { defineComponent, h, ref } from 'vue';
import { settings } from '@/lib/store';
import { usual } from '@/spreadsheet/numbers';
import { windowEditor, type State } from '@/spreadsheet/windowEditor';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const state = (revision: number): State => ({
  revision,
  changes: revision,
  canUndo: true,
  canRedo: false,
  dirty: true,
  changedSheets: ['List'],
  rows: 1,
  heading: 1,
});
const file = { name: 'List.xlsx', bytes: 9, handle: 'one', revision: 'x', info: null, error: null };

function start() {
  let revision = 0,
    release = () => {};
  const asked: string[] = [];
  const held = { next: false, sheets: [] as unknown[] },
    reopened: string[] = [];
  const ask = vi.fn(async (name: string, params?: { whole?: boolean }) => {
    asked.push(name);
    if (name === 'draft' && params?.whole) return { edits: [], steps: [{ op: 'book', stages: [], sheets: held.sheets }] };
    if (name === 'draft') return { edits: [{ row: 1, column: 1, value: 'a' }] };
    if (name === 'save') return { bytes: 9 };
    if (name === 'history') return state(revision);
    if (held.next) await new Promise<void>((resolve) => (release = resolve));
    return state(++revision);
  });
  let editor!: ReturnType<typeof windowEditor>;
  const w = mount(
    defineComponent({
      setup() {
        editor = windowEditor({
          file,
          sheet: () => 'List',
          range: ref({ firstRow: 1, firstColumn: 1, lastRow: 1, lastColumn: 1 }),
          grid: ref(),
          detail: ref(),
          ask: ask as never,
          busy: ref(''),
          error: ref(''),
          message: ref(''),
          filtered: () => false,
          allowed: () => true,
          numbers: () => usual,
          refresh: async () => {},
          reopen: async (name: string) => void reopened.push(name),
          replaced: () => {},
        } as Parameters<typeof windowEditor>[0]);
        return () => h('div');
      },
    }),
  );
  const edit = () => editor.run(() => editor.change([{ row: 1, column: 1, value: 'a' }]));
  return { w, editor, asked, reopened, edit, held, ask, release: () => release() };
}
beforeEach(() => {
  settings.keepUnsaved = true;
  call.mockReset().mockImplementation(async (name: string) => (name === 'pickSave' ? { grant: 'g' } : true));
});

it('takes the recovery copy after an edit that is on its way', async () => {
  vi.useFakeTimers();
  const s = start();
  await s.edit();
  s.held.next = true;
  await vi.advanceTimersByTimeAsync(1500);
  const second = s.edit();
  await vi.advanceTimersByTimeAsync(300);
  expect(s.asked).not.toContain('draft');
  s.release();
  await second;
  await vi.advanceTimersByTimeAsync(2000);
  expect(s.asked).toContain('draft');
  expect(s.editor.recoveryError.value).toBe('');
  expect(call.mock.calls.some(([, p]) => p?.params?.act === 'save')).toBe(true);
  s.w.unmount();
  vi.useRealTimers();
});

it('tries the recovery copy again when an edit overtook it', async () => {
  vi.useFakeTimers();
  const s = start();
  await s.edit();
  s.ask.mockImplementationOnce(async () => {
    void s.edit();
    throw Error('The workbook session changed.');
  });
  await vi.advanceTimersByTimeAsync(4000);
  expect(s.editor.recoveryError.value).toBe('');
  expect(s.asked).toContain('draft');
  s.w.unmount();
  vi.useRealTimers();
});

it('writes a typed cell once when Save follows at once', async () => {
  const s = start();
  await s.edit();
  s.editor.draft.value = { row: 1, column: 1, initial: '', text: 'typed' };
  s.held.next = true;
  const entered = s.editor.commit('Enter');
  await flushPromises();
  const saved = s.editor.save();
  s.held.next = false;
  s.release();
  expect([await entered, await saved]).toEqual([true, true]);
  // One change before, one for the typed cell. A second one would need another Undo.
  expect(s.asked.filter((n) => n === 'change')).toHaveLength(2);
  s.w.unmount();
});

it('opens a cell although the view changed while it was read', async () => {
  const s = start();
  s.ask
    .mockImplementationOnce(async () => undefined as never)
    .mockImplementationOnce(async () => ({ cell: { text: '00001', raw: '00001', kind: 'text' }, source: 1 }) as never);
  await s.editor.begin();
  expect(s.editor.draft.value?.text).toBe('00001');
  s.w.unmount();
});

it('writes a typed cell once when Enter is pressed twice', async () => {
  const s = start();
  s.editor.draft.value = { row: 1, column: 1, initial: '', text: 'typed' };
  s.held.next = true;
  const both = [s.editor.commit('Enter'), s.editor.commit('Enter')];
  await flushPromises();
  s.held.next = false;
  s.release();
  expect(await Promise.all(both)).toEqual([true, true]);
  expect(s.asked.filter((n) => n === 'change')).toHaveLength(1);
  s.w.unmount();
});

it('saves once when Save is pressed while an edit finishes', async () => {
  const s = start();
  await s.edit();
  s.held.next = true;
  const second = s.edit();
  await flushPromises();
  const first = s.editor.save(),
    again = s.editor.save();
  await flushPromises();
  expect(s.asked).not.toContain('save');
  s.release();
  await second;
  expect([await first, await again]).toEqual([true, false]);
  expect(s.asked.filter((n) => n === 'save')).toHaveLength(1);
  s.w.unmount();
});
it('keeps the changes of several sheets in one recovery copy', async () => {
  const s = start();
  await s.edit();
  const drafts = () =>
    call.mock.calls.filter(([, a]) => a?.kind === 'sheet.draft').map(([, a]) => [a.params.act, a.params.sheet]);
  await s.editor.checkpoint();
  await flushPromises();
  expect(s.ask).toHaveBeenLastCalledWith('draft', { whole: false });
  s.editor.state.value = { ...s.editor.state.value!, changedSheets: ['List', 'Other'] };
  await s.editor.checkpoint();
  await flushPromises();
  expect(s.ask).toHaveBeenLastCalledWith('draft', { whole: true });
  expect(drafts()).toEqual([
    ['save', 'List'],
    ['save', '*'],
    ['clear', 'List'],
  ]);
  // Back to one sheet: its own copy is there before the other one goes.
  s.editor.state.value = { ...s.editor.state.value!, changedSheets: ['List'] };
  await s.editor.checkpoint();
  await flushPromises();
  expect(drafts().slice(3)).toEqual([
    ['save', 'List'],
    ['clear', '*'],
  ]);
  s.w.unmount();
});
it('keeps nothing of a sheet with private fields, also after a copy was saved', async () => {
  const s = start();
  await s.edit();
  await s.editor.load({ ...state(1), changedSheets: ['List', 'Private'] }, false);
  s.held.sheets = [{ sheet: 'Private', edits: [{ row: 1, column: 1, value: 'the password' }], steps: [] }];
  await s.editor.checkpoint();
  await flushPromises();
  expect(call.mock.calls.filter(([, a]) => a?.params?.act === 'save')).toEqual([]);
  expect(s.editor.recoveryError.value).toContain('private fields');
  s.w.unmount();
});
it('shows a new sheet at once and keeps one recovery copy for the whole workbook', async () => {
  vi.useFakeTimers();
  const s = start();
  await s.edit();
  await vi.advanceTimersByTimeAsync(2000);
  const drafts = () =>
    call.mock.calls.filter(([, a]) => a?.kind === 'sheet.draft').map(([, a]) => [a.params.act, a.params.sheet]);
  expect(drafts()).toContainEqual(['save', 'List']);
  s.ask.mockImplementationOnce(async () => ({ revision: 9, reopen: 'New' }) as never);
  await s.editor.layout({ op: 'addSheet', name: 'New' });
  expect(s.reopened).toEqual(['New']);
  expect(s.editor.state.value?.revision).toBe(9);
  s.editor.state.value = { ...s.editor.state.value!, stages: 1, dirty: true };
  s.ask.mockImplementationOnce(async () => ({ edits: [], steps: [{ op: 'book', stages: [], sheets: [] }] }) as never);
  await s.editor.checkpoint();
  await vi.advanceTimersByTimeAsync(10);
  expect(drafts().slice(-2)).toEqual([
    ['save', '*'],
    ['clear', 'List'],
  ]);
  s.w.unmount();
  vi.useRealTimers();
});
