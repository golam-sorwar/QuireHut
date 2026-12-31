import { flushPromises, mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import type { HistoryItem } from '@/bindings/HistoryItem';
import { byDay } from '@/lib/history';

const calls = vi.hoisted(() => [] as string[]);
const listed = vi.hoisted(() => ({ items: [] as unknown[], fails: false }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: async (name: string) => {
    calls.push(name);
    if (name === 'clearHistory') {
      if (listed.fails) throw Error('One list is in use.');
      listed.items = [];
    }
    if (name === 'lastTabs') return [{ id: 'other' }];
    return name === 'history' ? listed.items : null;
  },
}));
import type { EarlierTab } from '@/bindings/EarlierTab';
import { clearedHistory, earlierTabs } from '@/lib/store';
import HistoryView from '@/views/HistoryView.vue';

const now = new Date(2026, 2, 1, 9, 0);
const item = (id: string, d: Date | null): HistoryItem => ({
  id,
  name: `${id}.pdf`,
  folder: 'Work',
  at: d ? d.getTime() / 1000 : 0,
  what: 'opened',
  file: null,
});
describe('days of the history', () => {
  it('follows the calendar and not twenty-four hours', () => {
    const d = byDay(
      [
        item('a', new Date(2026, 2, 1, 0, 1)),
        item('b', new Date(2026, 1, 28, 23, 59)),
        item('c', new Date(2026, 1, 28, 0, 0)),
        item('d', new Date(2025, 11, 24, 12, 0)),
        item('e', null),
      ],
      now,
    );
    expect(d.map((x) => x.list.map((h) => h.id).join())).toEqual(['a', 'b,c', 'd', 'e']);
    expect([d[0]!.name, d[1]!.name, d[3]!.name]).toEqual(['Today', 'Yesterday', 'Earlier']);
    expect(d[2]!.name).toContain('2025');
  });
});

describe('clearing the history', () => {
  it('says that saved spreadsheet views go too, before anything is removed', async () => {
    listed.items = [item('a', now), item('b', now)];
    const w = mount(HistoryView, { attachTo: document.body });
    await flushPromises();
    const button = () => w.findAll('.page-head .btn').find((b) => b.text() === 'Clear history')!;
    await button().trigger('click');
    const question = w.get('[role=dialog]');
    expect(question.text()).toContain('2 entries will be removed');
    expect(question.text()).toContain('Spreadsheet views saved only on this computer');
    expect(question.text()).toContain('Word tables lose their links to spreadsheets but keep their values');
    for (const more of [
      'form of numbers',
      'kept replies of API Studio',
      'earlier values of refreshed rows',
      'note you opened last',
      'can’t undo',
    ])
      expect(question.text()).toContain(more);
    await question
      .findAll('button')
      .find((b) => b.text() === 'Cancel')!
      .trigger('click');
    expect(calls).not.toContain('clearHistory');
    await button().trigger('click');
    await w.get('[role=dialog] .btn.primary').trigger('click');
    await flushPromises();
    expect(calls).toContain('clearHistory');
    expect(w.text()).toContain('Nothing here yet');
    w.unmount();
  });

  it('counts as cleared when one of the lists could not be removed', async () => {
    listed.items = [item('a', now)];
    listed.fails = true;
    const w = mount(HistoryView, { attachTo: document.body });
    await flushPromises();
    const before = clearedHistory.value;
    await w
      .findAll('.page-head .btn')
      .find((b) => b.text() === 'Clear history')!
      .trigger('click');
    await w.get('[role=dialog] .btn.primary').trigger('click');
    await flushPromises();
    expect(clearedHistory.value).toBe(before + 1);
    listed.fails = false;
    w.unmount();
  });

  it('takes a file that was removed from the list out of the tabs on Home as well', async () => {
    listed.items = [item('a', now)];
    const tab = (id: string): EarlierTab => ({ id, kind: 'document', tool: null, title: id, file: null, missing: true });
    earlierTabs.value = [tab('removed'), tab('other')];
    const w = mount(HistoryView, { attachTo: document.body });
    await flushPromises();
    await w.get('[aria-label="Remove a.pdf from the history"]').trigger('click');
    await flushPromises();
    expect(earlierTabs.value.map((t) => t.id)).toEqual(['other']);
    earlierTabs.value = [];
    w.unmount();
  });
});
