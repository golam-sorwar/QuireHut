import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import Reshape from '@/spreadsheet/Reshape.vue';
import { sequence } from '@/spreadsheet/sequence';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const active = { name: 'April.csv', handle: 'open', revision: 'a', bytes: 145, info: null, error: null };
const may = { ...active, name: 'May.csv', handle: 'next', revision: 'b' };
const result = {
  stamp: 'checked',
  headings: ['ID', 'Consent'],
  count: 18,
  sample: [['0001', 'yes']],
  inputs: [10, 8],
  labels: ['April.csv', 'May.csv'],
  review: {
    rows: 18,
    exact: 3,
    changed: 1,
    distinct: 14,
    blank: 0,
    matches: [{ first: { file: 0, row: 8 }, again: { file: 1, row: 2 }, values: ['0007', 'yes'] }],
    conflicts: [
      { first: { file: 0, row: 11 }, again: { file: 1, row: 5 }, key: '0010', column: 'Consent', before: 'yes', after: 'no' },
    ],
    disputed: 1,
    pages: 1,
    groups: [
      {
        id: 9,
        key: '0010',
        columns: ['Consent'],
        count: 2,
        total: 2,
        records: [
          { id: 9, origin: { file: 0, row: 11 }, values: ['yes'] },
          { id: 13, origin: { file: 1, row: 5 }, values: ['no'] },
        ],
      },
    ],
  },
};
const close: (() => void)[] = [];
beforeEach(() => {
  sequence.value = [];
  call.mockReset().mockImplementation(async (name) => {
    if (name === 'pickSave') return { grant: 'destination' };
    if (name === 'pickInputFolder') return [{ ...active, handle: 'reopened' }, may];
    if (name !== 'forget') throw Error(name);
  });
});
afterEach(() => close.splice(0).forEach((f) => f()));

async function panel() {
  const ask = vi.fn().mockResolvedValue(result);
  const w = mount(Reshape, { props: { file: active, headings: ['ID', 'Consent'], locked: false, ask } });
  close.push(() => w.unmount());
  const button = (name: string) => w.findAll('button').find((b) => b.text() === name)!;
  const press = async (name: string) => {
    await button(name).trigger('click');
    await flushPromises();
  };
  await w.get('select').setValue('append');
  await press('Choose input folder');
  return { ask, w, press, button };
}

it('counts the open file once even with a fresh handle and requires review of a changed consent', async () => {
  const { w, ask, press, button } = await panel();
  await press('Preview steps');
  expect(ask).toHaveBeenCalledWith('shape', expect.objectContaining({ repeatKey: 'ID' }), undefined, ['next']);
  expect(w.text()).toContain('April.csv · 10 rows');
  expect(w.text()).toContain('May.csv · 8 rows');
  expect(w.text()).toContain('14 distinct');
  expect(w.text()).toContain('3 exact');
  expect(w.text()).toContain('0007');
  expect(w.text()).toContain('0010');
  expect(w.text()).toContain('Consent: yes → no');
  expect(w.text()).toContain('May.csv · row 5');
  expect(button('Save clean copy').element.disabled).toBe(true);
  await w.get('[aria-label="Keep different rows"]').setValue(true);
  await press('Save clean copy');
  expect(ask).toHaveBeenLastCalledWith(
    'shape',
    expect.objectContaining({ reviewed: 'checked', resolutions: 'all' }),
    'destination',
    ['next'],
  );
  expect(sequence.value).toEqual([{ op: 'append', key: 'ID' }]);
});

it('keeps a whole source row per disputed key, even across pages, without deciding the next key', async () => {
  const { w, ask, press, button } = await panel();
  const review = { ...result.review, pages: 2, disputed: 2, changed: 2 };
  ask.mockResolvedValueOnce({ ...result, review });
  await press('Preview steps');
  const rows = w.findAll('input[type=radio]');
  expect(rows.every((r) => !(r.element as HTMLInputElement).checked)).toBe(true);
  await rows[1]!.setValue();
  expect(w.text()).toContain('17 result rows');
  expect(button('Save clean copy').element.disabled).toBe(true);
  const second = { ...review.groups[0], id: 0, key: '0001' };
  ask.mockResolvedValueOnce({ ...result, review: { ...review, groups: [second] } });
  await press('Next records');
  expect(ask).toHaveBeenLastCalledWith('shape', expect.objectContaining({ reviewed: 'checked', conflictPage: 1 }), undefined, [
    'next',
  ]);
  await w.findAll('input[type=radio]')[2]!.setValue();
  expect(button('Save clean copy').element.disabled).toBe(false);
  await press('Save clean copy');
  expect(ask).toHaveBeenLastCalledWith(
    'shape',
    expect.objectContaining({ reviewed: 'checked', resolutions: { 9: 13, 0: 'all' } }),
    'destination',
    ['next'],
  );
  expect(sequence.value).toEqual([{ op: 'append', key: 'ID' }]);
});

it('discards a selected row when the input folder or key changes', async () => {
  const { w, press, button } = await panel();
  await press('Preview steps');
  await w.get('input[type=radio]').setValue();
  expect(button('Save clean copy').element.disabled).toBe(false);
  await press('Refresh folder');
  await press('Preview steps');
  expect(button('Save clean copy').element.disabled).toBe(true);
  await w.get('input[type=radio]').setValue();
  await w.get('input[placeholder="Exact rows only"]').setValue('Consent');
  expect(button('Save clean copy')).toBeUndefined();
  await press('Preview steps');
  expect(button('Save clean copy').element.disabled).toBe(true);
});

it('excludes earlier inputs across steps without discarding another file with the same name and size', async () => {
  const { w, ask, press } = await panel();
  call.mockResolvedValueOnce([
    { ...may, handle: 'again' },
    { ...may, handle: 'different', revision: 'c' },
  ]);
  await press('Choose input folder');
  expect(w.text()).toContain('Already included');
  ask.mockResolvedValueOnce({ ...result, inputs: [10, 8, 8], labels: ['1. April.csv', '2. May.csv', '3. May.csv'] });
  await press('Preview steps');
  expect(w.text()).toContain('2. May.csv · row 5');
  expect(w.text()).toContain('3. May.csv · 8 rows');
  expect(ask).toHaveBeenCalledWith(
    'shape',
    expect.objectContaining({
      steps: [
        { op: 'append', key: 'ID', sources: [0] },
        { op: 'append', key: 'ID', sources: [1] },
      ],
    }),
    undefined,
    ['next', 'different'],
  );
});

it('refreshes through the picker and invalidates the preview on file or output changes', async () => {
  const { w, ask, press, button } = await panel();
  await press('Preview steps');
  call.mockResolvedValueOnce([]);
  await press('Refresh folder');
  expect(button('Save clean copy')).toBeTruthy();
  call.mockResolvedValueOnce([
    { ...may, handle: 'new' },
    { ...may, name: 'June.csv', revision: 'c', handle: 'june' },
  ]);
  await press('Refresh folder');
  expect(button('Save clean copy')).toBeUndefined();
  expect(w.text()).toContain('June.csv');
  await w.get('[aria-label="Include June.csv"]').setValue(true);
  await w.get('[aria-label="Include May.csv"]').setValue(false);
  await w.get('[aria-label="Add source file column"]').setValue(true);
  await press('Preview steps');
  expect(ask).toHaveBeenLastCalledWith('shape', expect.objectContaining({ sourceColumn: true, removeExact: false }), undefined, [
    'june',
  ]);
  await w.get('[aria-label="Remove exact repeats"]').setValue(true);
  expect(button('Save clean copy')).toBeUndefined();
  await press('Preview steps');
  expect(ask).toHaveBeenLastCalledWith('shape', expect.objectContaining({ removeExact: true }), undefined, ['june']);
  expect(button('Save clean copy').element.disabled).toBe(true);
});

it('blocks a folder with no other readable files and releases only picker handles', async () => {
  call.mockResolvedValueOnce([
    active,
    { ...active, handle: 'alias' },
    { ...may, handle: '', error: { code: 'permissionDenied' } },
  ]);
  const { w, ask, button, press } = await panel();
  expect(w.text()).toContain('May.csv · Unreadable');
  expect(button('Preview steps').element.disabled).toBe(true);
  await press('Remove');
  expect(call).toHaveBeenCalledWith('forget', { handles: ['alias'] });
  expect(ask).not.toHaveBeenCalled();
});

it('does not save a review for a file that changed while the destination was being chosen', async () => {
  const { w, ask, press, button } = await panel();
  await press('Preview steps');
  await w.get('[aria-label="Keep different rows"]').setValue(true);
  call.mockImplementationOnce(async () => {
    await w.setProps({ file: { ...active, revision: 'updated' } });
    return { grant: 'no-longer-current' };
  });
  await press('Save clean copy');
  expect(ask).toHaveBeenCalledTimes(1);
  expect(button('Save clean copy')).toBeUndefined();
});
