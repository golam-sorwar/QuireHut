import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CareItem } from '@/bindings/CareItem';
import type { CarePlan } from '@/bindings/CarePlan';
import type { CareRecovery } from '@/bindings/CareRecovery';
import { careProgress } from '@/lib/store';
import CacheReview from '@/components/system-care/cleanup/CacheReview.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const context: SystemCareContext = {
  tabId: 'test',
  revision: 1,
  visible: true,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
const cache: CareItem = {
  id: 'secret-item',
  source: 'Example cache',
  name: 'Cache item one',
  keeper: null,
  modified: 1000,
  bytes: 42,
  discardable: true,
  decision: {
    eligible: true,
    suggested: false,
    reversible: true,
    destination: 'recovery',
    reason: 'Review first.',
    group: 'cache',
    discardable: true,
    typed: true,
  },
};
const other = { ...cache, id: 'secret-other', name: 'Cache item two', bytes: 123 };
const copy = { ...cache, name: 'Copies / demo.pdf', source: 'Exact copy', keeper: 'Originals / demo.pdf' };
const plan: CarePlan = {
  plan: 'secret-plan',
  items: [cache, other],
  skipped: 1,
  limited: true,
  sources: [{ name: 'Example browser', status: 'In use or locked', count: 0 }],
};
const records: CareRecovery = {
  unavailable: 1,
  released: 0,
  batches: [
    { batch: 'secret-copies', cache: false, when: 2000, items: [copy] },
    { batch: 'secret-caches', cache: true, when: 1000, items: [cache, other] },
  ],
};
const field = (name: string) => `[data-testid="sc-${name}"]`;

function open(browser = false) {
  const panel = mount(CacheReview, { props: { context, browser } });
  const click = async (name: string) => {
    await panel.get(field(name)).trigger('click');
    await flushPromises();
  };
  return { panel, click };
}

enableAutoUnmount(afterEach);
beforeEach(() => {
  call.mockReset().mockResolvedValue(null);
});
afterEach(() => {
  vi.useRealTimers();
});

describe('cleanup review and recovery', () => {
  it('leaves held downloads in Recovery when something may be installing', async () => {
    const held = { ...cache, source: 'npm downloads' };
    const outcome = { id: held.id, name: held.name, bytes: held.bytes, status: 'ask', open: ['Node'] };
    call.mockImplementation(async (name) =>
      name === 'careRecovery'
        ? { ...records, batches: [{ batch: 'held', cache: true, when: 1, items: [held] }] }
        : name === 'careDiscardCache'
          ? { batch: '', outcomes: [outcome] }
          : null,
    );
    const { panel, click } = open();
    await click('recovery');
    await click('discard');
    await panel.get(field('discard-word')).setValue('DELETE');
    await click('clean-confirm');
    expect(panel.get(field('idle-question')).text()).toContain(
      'Node is open. If npm, pnpm or Yarn is installing something now, wait until it has finished.',
    );
    await click('idle-no');
    expect(panel.get(field('clean-results')).text()).toContain('Something may be installing');
    expect(call.mock.calls.some(([name]) => name === 'careNothingInstalling')).toBe(false);
    expect(call.mock.calls.filter(([name]) => name === 'careDiscardCache')).toHaveLength(1);
  });

  it('deletes nothing when Stop is pressed while it asks about an open program', async () => {
    const npm = { ...cache, source: 'npm downloads' };
    const script = { ...other, source: 'VS Code · compiled scripts' };
    call.mockImplementation(async (name, args) =>
      name === 'careRecovery'
        ? { ...records, batches: [{ batch: 'held', cache: true, when: 1, items: [npm, script] }] }
        : name === 'careDiscardCache'
          ? args.items.includes(npm.id)
            ? {
                batch: '',
                outcomes: [
                  { ...npm, status: 'ask', open: ['Node'] },
                  { ...script, status: 'waiting' },
                ],
              }
            : { batch: 'held', outcomes: [{ ...script, status: 'discarded' }] }
          : null,
    );
    const { panel, click } = open();
    await click('recovery');
    await click('discard');
    await panel.get(field('discard-word')).setValue('DELETE');
    await click('clean-confirm');
    await click('changing-stop');
    expect(call.mock.calls.filter(([name]) => name === 'careDiscardCache')).toHaveLength(1);
    expect(
      panel
        .get(field('clean-results'))
        .text()
        .match(/You stopped this/g),
    ).toHaveLength(2);
  });

  it('returns to Recovery after inspecting Recovery without showing cleanup tools', async () => {
    call.mockResolvedValueOnce(records);
    const panel = mount(CacheReview, { props: { safety: true, context: { ...context, guidedTask: 'recovery' } } });
    await flushPromises();
    expect(panel.get(field('task-back')).text()).toContain('Recovery');
    expect(panel.find(field('quick')).exists()).toBe(false);
    await panel.get(field('task-back')).trigger('click');
    expect(panel.emitted('close')).toHaveLength(1);
  });
  it('restores only the reviewed IDs after restart and shows failures alongside successful groups', async () => {
    const { panel, click } = open();
    const build = { ...cache, id: 'build', source: 'Python · compiled modules' };
    call.mockResolvedValueOnce({
      ...records,
      batches: [...records.batches, { batch: 'project', cache: false, project: true, items: [build], when: 500 }],
    });
    await click('recovery');
    expect(panel.text()).toContain('Project builds');
    await click('restore-groups');
    expect(panel.get(field('clean-confirm')).attributes('disabled')).toBeDefined();
    expect(panel.find(field('discard-word')).exists()).toBe(false);
    expect(call).toHaveBeenCalledTimes(1);
    await panel.get(field('clean-closed')).setValue(true);
    call
      .mockResolvedValueOnce({ batch: 'secret-copies', outcomes: [{ ...copy, status: 'restored' }] })
      .mockRejectedValueOnce(new Error('private'))
      .mockResolvedValueOnce({ batch: 'project', outcomes: [{ ...build, status: 'conflict' }] });
    await click('clean-confirm');
    expect(call.mock.calls.slice(1)).toEqual([
      ['careRestore', { batch: 'secret-copies', items: [copy.id] }],
      ['careRestore', { batch: 'secret-caches', items: [cache.id, other.id] }],
      ['careRestore', { batch: 'project', items: [build.id] }],
    ]);
    const result = panel.get(field('clean-results')).text();
    expect(result).toContain('Restored');
    expect(result).toContain('unverified');
    expect(result).toContain('Name in use');
    expect(result).not.toContain('private');
  });
  it('allows selecting one cache source independently and requires a separate preview', async () => {
    const { panel, click } = open();
    call.mockResolvedValueOnce({ ...plan, items: [cache, other, { ...other, id: 'third', source: 'Another cache' }] });
    await click('caches');
    await click('cache-group');
    const inputs = () => panel.findAll<HTMLInputElement>(field('clean-item')).map((el) => el.element.checked);
    expect(inputs()).toEqual([true, true, false]);
    await click('cache-group');
    expect(inputs()).toEqual([false, false, false]);
    expect(call).toHaveBeenCalledTimes(1);
  });

  it('only moves explicitly selected cache items after a fresh confirmation and preserves results through refresh', async () => {
    const { panel, click } = open();
    expect(call).not.toHaveBeenCalled();
    call.mockResolvedValueOnce(plan);
    await click('caches');
    expect(call).toHaveBeenCalledWith('careCaches', { id: expect.any(String), browser: false });
    expect(panel.text()).toContain('Partial review');
    expect(panel.text()).toContain('In use or locked');
    expect(panel.html()).not.toContain('secret-');
    expect(panel.get(field('clean-preview')).attributes('disabled')).toBeDefined();
    const options = panel.findAll<HTMLInputElement>(field('clean-item'));
    expect(options.map((input) => input.element.checked)).toEqual([false, false]);
    await options[1]!.setValue(true);
    await click('clean-preview');
    expect(panel.get('[role="dialog"]').text()).toContain('1 item · 123 bytes');
    expect(panel.get(field('clean-summary')).text()).toContain(other.name);
    expect(panel.get(field('clean-summary')).text()).not.toContain(cache.name);
    await panel.get(field('clean-closed')).setValue(true);
    await click('clean-cancel');
    await click('clean-preview');
    expect(panel.get(field('clean-confirm')).attributes('disabled')).toBeDefined();
    expect(call).toHaveBeenCalledTimes(1);
    await panel.get(field('clean-closed')).setValue(true);
    call.mockResolvedValueOnce({ batch: 'secret-move', outcomes: [{ ...other, status: 'moved' }] });
    await click('clean-confirm');
    expect(call).toHaveBeenLastCalledWith('careApply', { plan: plan.plan, items: [other.id] });
    expect(call).toHaveBeenCalledTimes(2);
    expect(panel.emitted('request')).toEqual([[{ type: 'refresh' }]]);
    await panel.setProps({ context: { ...context, revision: 2, busy: true } });
    expect(panel.get(field('clean-results')).text()).toContain('Moved to Recovery');
    expect(panel.get(field('clean-undo')).attributes('disabled')).toBeDefined();
    await panel.setProps({ context: { ...context, revision: 2 } });
    await click('clean-undo');
    expect(panel.get(field('clean-confirm')).attributes('disabled')).toBeDefined();
    await panel.get(field('clean-closed')).setValue(true);
    call.mockResolvedValueOnce({ batch: 'secret-move', outcomes: [{ ...other, status: 'conflict' }] });
    await click('clean-confirm');
    expect(call).toHaveBeenLastCalledWith('careRestore', { batch: 'secret-move', items: [other.id] });
    expect(panel.get(field('clean-results')).text()).toContain('Nothing replaced');
    expect(panel.html()).not.toContain('secret-');
  });

  it('offers only extra copies, handles a cancelled picker and clears names on leaving', async () => {
    const { panel, click } = open();
    await click('copies');
    expect(call).toHaveBeenCalledWith('careCopies', { id: expect.any(String) });
    expect(panel.find(field('clean-item')).exists()).toBe(false);
    call.mockResolvedValueOnce({ ...plan, items: [copy], sources: [] });
    await click('copies');
    expect(panel.findAll(field('clean-item'))).toHaveLength(1);
    await panel.get(field('clean-item')).setValue(true);
    await click('clean-preview');
    expect(panel.get(field('clean-summary')).text()).toContain(copy.keeper);
    expect(panel.find(field('clean-closed')).exists()).toBe(false);
    call.mockResolvedValueOnce({ batch: 'secret-move', outcomes: [{ ...copy, status: 'skipped' }] });
    await click('clean-confirm');
    expect(call).toHaveBeenLastCalledWith('careApply', { plan: plan.plan, items: [copy.id] });
    expect(panel.get(field('clean-results')).text()).toContain('Skipped');
    expect(panel.find(field('clean-undo')).exists()).toBe(false);
    // Another tab in front keeps the result. A different Computer Care tab never sees these names.
    await panel.setProps({ context: { ...context, visible: false } });
    expect(panel.html()).toContain('demo.pdf');
    await panel.setProps({ context: { ...context, tabId: 'another' } });
    expect(panel.html()).not.toContain('demo.pdf');
  });

  it('checks browser caches alone and can undo the current batch without opening other receipts', async () => {
    const { panel, click } = open(true);
    expect(call).not.toHaveBeenCalled();
    expect(panel.find(field('recovery')).exists()).toBe(false);
    expect(panel.find(field('copies')).exists()).toBe(false);
    call.mockResolvedValueOnce(plan);
    await click('browser-cache');
    expect(call).toHaveBeenCalledWith('careCaches', { id: expect.any(String), browser: true });
    for (const input of panel.findAll(field('clean-item'))) await input.setValue(true);
    await click('clean-preview');
    await panel.get(field('clean-closed')).setValue(true);
    call.mockResolvedValueOnce({
      batch: 'browser',
      outcomes: [
        { ...cache, status: 'skipped' },
        { ...other, status: 'moved' },
      ],
    });
    await click('clean-confirm');
    await click('clean-undo');
    expect(panel.get(field('clean-summary')).text()).not.toContain(cache.name);
    expect(panel.get(field('clean-summary')).text()).toContain(other.name);
    await panel.get(field('clean-closed')).setValue(true);
    call.mockResolvedValueOnce({ batch: 'browser', outcomes: [{ ...other, status: 'restored' }] });
    await click('clean-confirm');
    expect(call.mock.calls.map(([name]) => name)).toEqual(['careCaches', 'careApply', 'careRestore']);
    expect(panel.get(field('clean-results')).text()).toContain('Restored');
  });

  it('restores a saved copy batch without offering permanent removal', async () => {
    const { panel, click } = open();
    call.mockResolvedValueOnce(records);
    await click('recovery');
    expect(call).toHaveBeenCalledWith('careRecovery');
    expect(panel.text()).toContain('1 entry unavailable');
    expect(panel.findAll(field('restore'))).toHaveLength(2);
    expect(panel.findAll(field('discard'))).toHaveLength(1);
    await click('restore');
    expect(panel.get(field('clean-summary')).text()).toContain(copy.name);
    expect(panel.find(field('clean-closed')).exists()).toBe(false);
    call.mockResolvedValueOnce({ batch: 'secret-copies', outcomes: [{ ...copy, status: 'restored' }] });
    await click('clean-confirm');
    expect(call).toHaveBeenLastCalledWith('careRestore', { batch: 'secret-copies', items: [copy.id] });
  });

  it('moves copies, leftovers and project builds to Trash and offers Open Trash', async () => {
    const { panel, click } = open();
    const leftoverItem = { ...cache, id: 'left-1', source: 'Discord', name: 'Cache item left' };
    const projectItem = { ...cache, id: 'proj-1', source: 'Rust · incremental builds', name: 'incremental / dep-graph.bin' };
    call.mockResolvedValueOnce({
      unavailable: 0,
      released: 0,
      batches: [
        { batch: 'secret-copies', cache: false, when: 3000, items: [copy] },
        { batch: 'secret-leftover', cache: false, leftover: true, when: 2000, items: [leftoverItem] },
        { batch: 'secret-project', cache: false, project: true, when: 1000, items: [projectItem] },
      ],
    });
    await click('recovery');
    expect(panel.findAll(field('discard'))).toHaveLength(0);
    expect(panel.findAll(field('trash-batch'))).toHaveLength(3);
    await panel.findAll(field('trash-batch'))[0]!.trigger('click');
    await flushPromises();
    const dialog = panel.get('[role="dialog"]').text();
    expect(dialog).toContain('Move to Trash');
    expect(dialog).toContain('empty');
    expect(panel.find(field('discard-word')).exists()).toBe(false);
    expect(panel.get(field('clean-confirm')).attributes('disabled')).toBeUndefined();
    call.mockResolvedValueOnce({ batch: 'secret-copies', outcomes: [{ ...copy, status: 'trashed' }] });
    await click('clean-confirm');
    expect(call).toHaveBeenLastCalledWith('careTrashItems', { batch: 'secret-copies', items: [copy.id] });
    const result = panel.get(field('clean-results')).text();
    expect(result).toContain('In Trash');
    expect(result).toContain('empty');
    await click('open-trash');
    expect(call).toHaveBeenLastCalledWith('careOpenTrash');
  });

  it('keeps a review, its question and a running deletion through a tab change, and stops what is left', async () => {
    const { panel, click } = open();
    const scripts = ['one', 'two', 'three'].map((id) => ({
      ...cache,
      id,
      name: 'Cache item ' + id,
      source: 'VS Code · compiled scripts',
      releases: true,
    }));
    const expires = new Date(2027, 1, 3, 12).getTime();
    call.mockResolvedValueOnce({
      unavailable: 0,
      released: 0,
      batches: [
        { batch: 'dated', cache: true, when: 2000, expires, items: [...scripts, cache] },
        { batch: 'kept', cache: true, when: 1000, items: [scripts[0]] },
      ],
    });
    await click('recovery');
    expect(panel.findAll(field('expires'))).toHaveLength(1);
    expect(panel.get(field('expires')).text()).toContain('3 items released after');
    expect(panel.get(field('expires')).text()).toContain('2027');
    await panel.findAll(field('discard'))[1]!.trigger('click');
    const away = { context: { ...context, visible: false } };
    await panel.setProps(away);
    expect(panel.find('[role="dialog"]').exists()).toBe(false);
    await panel.setProps({ context });
    expect(panel.get('[role="dialog"]').text()).toContain('1 item');
    await click('clean-cancel');

    await panel.findAll(field('discard'))[0]!.trigger('click');
    await panel.get(field('discard-word')).setValue('DELETE');
    let finish!: (reply: unknown) => void;
    call.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    await click('clean-confirm');
    careProgress.value = { item: 'one', status: 'discarded' };
    careProgress.value = { item: 'of-another-tab', status: 'moved' };
    await flushPromises();
    expect(panel.text()).toContain('Deleting · 1 of 4');
    await panel.setProps(away);
    expect(call).not.toHaveBeenCalledWith('cancelSystemCare', expect.anything());
    await panel.setProps({ context });
    await click('changing-stop');
    expect(call).toHaveBeenLastCalledWith('cancelSystemCare', { id: 'care-moves', change: 'dated' });
    finish({
      batch: 'dated',
      outcomes: [...scripts, cache].map((item, i) => ({ ...item, status: i ? 'stopped' : 'discarded' })),
    });
    await flushPromises();
    const result = panel.get(field('clean-results')).text();
    expect(result).toContain('Permanently deleted');
    expect(result.match(/You stopped this · Left where it was/g)).toHaveLength(3);
  });

  it('keeps the result of a running change when the list of tools is asked for meanwhile', async () => {
    const { panel, click } = open();
    call.mockResolvedValueOnce(records);
    await click('recovery');
    await click('restore-groups');
    await panel.get(field('clean-closed')).setValue(true);
    let finish!: (reply: unknown) => void;
    call.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    call.mockResolvedValueOnce({
      batch: 'secret-caches',
      outcomes: [cache, other].map((item) => ({ ...item, status: 'restored' })),
    });
    await click('clean-confirm');
    await panel.setProps({ context: { ...context, guidedTask: 'tools' } });
    finish({ batch: 'secret-copies', outcomes: [{ ...copy, status: 'restored' }] });
    await flushPromises();
    expect(panel.find(field('clean-results')).exists()).toBe(true);
    // Asked for again when nothing runs, the list opens.
    await panel.setProps({ context });
    await panel.setProps({ context: { ...context, guidedTask: 'tools' } });
    expect(panel.find(field('clean-results')).exists()).toBe(false);
  });

  it('restores no further group after Stop and names each file that stays', async () => {
    const { panel, click } = open();
    call.mockResolvedValueOnce(records);
    await click('recovery');
    await click('restore-groups');
    await panel.get(field('clean-closed')).setValue(true);
    let finish!: (reply: unknown) => void;
    call.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    await click('clean-confirm');
    await click('changing-stop');
    expect(call).toHaveBeenLastCalledWith('cancelSystemCare', { id: 'care-moves', change: 'secret-copies' });
    finish({ batch: 'secret-copies', outcomes: [{ ...copy, status: 'restored' }] });
    await flushPromises();
    expect(call.mock.calls.filter(([name]) => name === 'careRestore')).toHaveLength(1);
    expect(
      panel
        .get(field('clean-results'))
        .text()
        .match(/You stopped this/g),
    ).toHaveLength(2);
  });

  it('says what was released and when Trash did not take an item', async () => {
    const { panel, click } = open();
    call.mockResolvedValueOnce({
      unavailable: 0,
      released: 2,
      batches: [{ batch: 'secret-copies', cache: false, when: 3000, items: [copy] }],
    });
    await click('recovery');
    expect(panel.get(field('released')).text()).toContain('2 held caches released since you opened QuireHut');
    await click('trash-batch');
    call.mockResolvedValueOnce({ batch: 'secret-copies', outcomes: [{ ...copy, status: 'untrashed' }] });
    await click('clean-confirm');
    expect(panel.get(field('clean-results')).text()).toContain('Trash did not take it · Still in Recovery');
  });

  it('names just the chosen file and restores only that item from a larger group', async () => {
    const { panel, click } = open();
    call.mockResolvedValueOnce(records);
    await click('recovery');
    const group = panel.findAll('.batch details')[1]!;
    (group.element as HTMLDetailsElement).open = true;
    await group.trigger('toggle');
    await group.findAll(field('restore-one'))[1]!.trigger('click');
    const dialog = panel.get('[role="dialog"]');
    expect(dialog.text()).toContain('Restore this file?');
    expect(dialog.text()).toContain(other.name);
    expect(dialog.text()).not.toContain(cache.name);
    expect(dialog.text()).not.toContain('entire batch');
    expect(panel.get(field('clean-confirm')).text()).toBe('Restore file');
    expect(panel.get(field('clean-confirm')).attributes('disabled')).toBeDefined();
    await panel.get(field('clean-closed')).setValue(true);
    call.mockResolvedValueOnce({ batch: 'secret-caches', outcomes: [{ ...other, status: 'restored' }] });
    await click('clean-confirm');
    expect(call).toHaveBeenLastCalledWith('careRestore', { batch: 'secret-caches', items: [other.id] });
  });

  it('requires an exact typed warning for the whole cache batch each time', async () => {
    const { panel, click } = open();
    call.mockResolvedValueOnce(records);
    await click('recovery');
    await click('discard');
    const summary = panel.get('[role="dialog"]').text();
    expect(summary).toContain('2 items · 165 bytes');
    expect(summary).not.toContain(copy.name);
    expect(summary).toContain('cannot undo');
    await panel.get(field('discard-word')).setValue('delete');
    expect(panel.get(field('clean-confirm')).attributes('disabled')).toBeDefined();
    await panel.get(field('discard-word')).setValue('DELETE');
    await click('clean-cancel');
    await click('discard');
    expect(panel.get(field('clean-confirm')).attributes('disabled')).toBeDefined();
    expect(call).toHaveBeenCalledTimes(1);
    await panel.get(field('discard-word')).setValue('DELETE');
    call.mockResolvedValueOnce({
      batch: 'secret-caches',
      availableChange: -1500,
      outcomes: [
        { ...cache, status: 'discarded' },
        { ...other, status: 'skipped' },
      ],
    });
    await click('clean-confirm');
    expect(call).toHaveBeenLastCalledWith('careDiscardCache', {
      batch: 'secret-caches',
      items: [cache.id, other.id],
      confirmation: 'DELETE',
    });
    expect(panel.get(field('clean-results')).text()).toContain('Permanently deleted');
    expect(panel.get(field('space-change')).text()).toContain('Free space down');
    expect(panel.get(field('clean-results')).text()).toContain('Skipped');
  });

  it('uses one confirm button for compiled scripts and browser caches and keeps DELETE for package downloads', async () => {
    const { panel, click } = open();
    const scriptItem = {
      ...cache,
      decision: undefined,
      typed: false,
      id: 'scr-1',
      source: 'VS Code · compiled scripts',
      name: 'Cache item s',
    };
    const browserItem = {
      ...cache,
      decision: undefined,
      typed: false,
      id: 'brw-1',
      source: 'Chrome · Default',
      name: 'Cache item b',
    };
    const pkgItem = { ...cache, decision: undefined, typed: true, id: 'pkg-1', source: 'npm downloads', name: 'Cache item p' };
    call.mockResolvedValueOnce({
      unavailable: 0,
      released: 0,
      batches: [
        { batch: 'b-script', cache: true, when: 3000, items: [scriptItem] },
        { batch: 'b-browser', cache: true, when: 2000, items: [browserItem] },
        { batch: 'b-pkg', cache: true, when: 1000, items: [pkgItem] },
      ],
    });
    await click('recovery');
    await panel.findAll(field('discard'))[0]!.trigger('click');
    await flushPromises();
    expect(panel.find(field('discard-word')).exists()).toBe(false);
    expect(panel.get(field('clean-confirm')).attributes('disabled')).toBeUndefined();
    call.mockResolvedValueOnce({ batch: 'b-script', outcomes: [{ ...scriptItem, status: 'discarded' }] });
    await click('clean-confirm');
    expect(call).toHaveBeenLastCalledWith('careDiscardCache', {
      batch: 'b-script',
      items: ['scr-1'],
      confirmation: 'CONFIRM',
    });

    await click('task-back');
    call.mockResolvedValueOnce({
      unavailable: 0,
      released: 0,
      batches: [{ batch: 'b-pkg', cache: true, when: 1000, items: [pkgItem] }],
    });
    await click('recovery');
    await click('discard');
    expect(panel.find(field('discard-word')).exists()).toBe(true);
    expect(panel.get(field('clean-confirm')).attributes('disabled')).toBeDefined();
    await panel.get(field('discard-word')).setValue('DELETE');
    call.mockResolvedValueOnce({ batch: 'b-pkg', outcomes: [{ ...pkgItem, status: 'discarded' }] });
    await click('clean-confirm');
    expect(call).toHaveBeenLastCalledWith('careDiscardCache', {
      batch: 'b-pkg',
      items: ['pkg-1'],
      confirmation: 'DELETE',
    });
  });

  it('lets the person choose automatic release after 7 or 30 days for rebuildable caches only', async () => {
    const { panel, click } = open();
    call.mockResolvedValueOnce(records);
    await click('recovery');
    const select = panel.get<HTMLSelectElement>(field('auto-release'));
    expect(select.element.value).toBe('0');
    expect(panel.text()).toContain('rebuild themselves');
    await select.setValue('7');
    await flushPromises();
    expect(call).toHaveBeenLastCalledWith(
      'setSettings',
      expect.objectContaining({ settings: expect.objectContaining({ careAutoReleaseDays: 7 }) }),
    );
  });

  it('cancels the active check and dismisses a plan arriving after cancellation', async () => {
    const { panel, click } = open();
    let finish!: (value: CarePlan) => void;
    call.mockReturnValueOnce(
      new Promise<CarePlan>((resolve) => {
        finish = resolve;
      }),
    );
    await click('copies');
    const id = call.mock.calls[0]![1].id;
    await click('clean-stop');
    expect(call).toHaveBeenLastCalledWith('cancelSystemCare', { id });
    finish({ ...plan, items: [copy] });
    await flushPromises();
    expect(call).toHaveBeenLastCalledWith('careDismiss', { plan: plan.plan });
    expect(panel.html()).not.toContain(copy.name);
    expect(panel.find(field('clean-preview')).exists()).toBe(false);
  });

  it('drops the plan and an open confirmation after five minutes', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
    const { panel, click } = open();
    call.mockResolvedValueOnce(plan);
    await click('caches');
    await panel.get(field('clean-item')).setValue(true);
    await click('clean-preview');
    await vi.advanceTimersByTimeAsync(300_000);
    expect(panel.find('[role="dialog"]').exists()).toBe(false);
    expect(panel.text()).toContain('expired');
    expect(call).toHaveBeenLastCalledWith('careDismiss', { plan: plan.plan });
  });

  it('hides native errors and discards a stale plan on refresh', async () => {
    const { panel, click } = open();
    call.mockRejectedValueOnce(new Error('/private/synthetic/example'));
    await click('caches');
    expect(panel.get('[role="alert"]').text()).not.toContain('/private/');
    call.mockResolvedValueOnce(plan);
    await click('caches');
    await panel.setProps({ context: { ...context, revision: 2 } });
    expect(call).toHaveBeenLastCalledWith('careDismiss', { plan: plan.plan });
    expect(panel.find(field('clean-item')).exists()).toBe(false);
  });
});
