import { defineComponent, h, nextTick, ref, shallowRef } from 'vue';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CareItem } from '@/bindings/CareItem';
import type { CarePlan } from '@/bindings/CarePlan';
import type { CareResult } from '@/bindings/CareResult';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import { settings } from '@/lib/store';
import { useCareRun } from '@/lib/system-care/careRun';
import { shareCarePlan } from '@/lib/system-care/sharedPlan';
import { freshness } from '@/lib/system-care/maintenance/model';
import CareCheck from '@/components/system-care/CareCheck.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

function item(id: string, source: string, bytes: number, keeper: string | null = null): CareItem {
  const cache = ['script', 'archive', 'page'].includes(id);
  return {
    id,
    name: 'Example ' + id,
    bytes,
    source,
    keeper,
    modified: 123,
    decision: {
      eligible: id !== 'preview',
      suggested: id === 'script',
      reversible: id !== 'preview',
      destination: cache ? 'recovery' : 'trash',
      reason: 'Review before moving.',
      group: id === 'script' ? 'cache' : id === 'archive' ? 'packages' : id === 'page' ? 'browser' : 'other',
      area: id === 'archive' ? 'packages|npm cache' : undefined,
      discardable: cache,
      typed: id === 'archive',
    },
  };
}
function group(plan: string, ...items: CareItem[]): CarePlan {
  const sources = [...new Set(items.map((i) => i.source))].map((name) => ({
    name,
    status: 'Checked',
    count: items.filter((i) => i.source === name).length,
  }));
  return { plan, items, sources, skipped: 0, limited: false };
}
const script = item('script', 'VS Code · compiled scripts', 10);
const pkg = item('archive', 'npm downloads', 20);
const web = item('page', 'Firefox · profile 1', 30);
const copy = item('copy', 'Exact copy', 40, 'Original');
const other = item('other', 'Exact copy', 50, 'Original');
const leftover = item('left', 'Former app', 60);
const thumbnail = item('preview', 'Thumbnail cache · normal', 70);
const bytecode = item('build', 'Python · compiled modules', 80);
const all = [script, pkg, web, copy, other, leftover, thumbnail, bytecode];
const requestFor = (name: string) => call.mock.calls.filter(([cmd]) => cmd === name).map(([, args]) => args);
type Args = { browser?: boolean; items?: string[]; plan?: string; batch?: string };
function receipt(args: Args, status: string): CareResult {
  return {
    batch: args.batch ?? 'receipt-' + args.plan,
    outcomes: args.items!.map((id) => {
      const row = all.find((i) => i.id === id)!;
      return { id, name: row.name, bytes: row.bytes, status };
    }),
  };
}
function answer(name: string, args: Args = {}) {
  if (name === 'careCaches') return args.browser ? group('browser', web) : group('cache', script, pkg, thumbnail);
  if (name === 'careRecovery') return { batches: [], unavailable: 0 };
  if (name === 'careApply') return receipt(args, 'moved');
  if (name === 'careRestore') return receipt(args, 'restored');
  if (name === 'careDiscardCache') return receipt(args, 'discarded');
  return null;
}

enableAutoUnmount(afterEach);
beforeEach(() => {
  call.mockReset().mockImplementation(async (name, args) => answer(name, args));
  settings.careIgnored = [];
  settings.keepCareTotals = false;
  settings.careFolderChoice = undefined;
  settings.careProtectedChoice = undefined;
});
afterEach(() => {
  vi.useRealTimers();
  settings.careIgnored = [];
});
async function open() {
  const context = shallowRef<SystemCareContext>({
    tabId: 'example',
    visible: true,
    revision: 0,
    busy: false,
    error: '',
    folder: null,
    snapshot: null,
  });
  /** Another room of Computer Care, such as Recovery, can be in front instead of the receipt. */
  const front = ref(true);
  const change = (patch: Partial<SystemCareContext>) => {
    context.value = { ...context.value, ...patch };
  };
  const refreshes: number[] = [];
  // The actual host immediately becomes busy when asked for a fresh observation.
  function receive(event: SystemCareRequest) {
    if (event.type === 'refresh') {
      refreshes.push(requestFor('careRestore').length);
      change({ busy: true });
    }
  }
  let plan!: ReturnType<typeof shareCarePlan>;
  const view = mount(
    defineComponent({
      setup() {
        const run = useCareRun(() => context.value, receive);
        plan = shareCarePlan(run, () => (run.stage.value = 'review'));
        return () =>
          h(CareCheck, {
            context: { ...context.value, visible: context.value.visible && front.value },
            enabled: !context.value.busy,
            onRequest: receive,
          });
      },
    }),
  );
  const { run } = plan;
  await run.start();
  await nextTick();
  function combine() {
    const browser = plan.groups.value.find((g) => g.kind === 'privacy')!;
    plan.toggle(browser.key);
    expect(plan.add('copies', group('personal', copy), ['copy'])).toBe(true);
    expect(plan.add('leftovers', group('old', leftover), ['left'])).toBe(true);
  }
  return { view, plan, run, change, front, combine, refreshes };
}
const moves = [
  { plan: 'cache', items: ['script'] },
  { plan: 'browser', items: ['page'] },
  { plan: 'personal', items: ['copy'] },
  { plan: 'old', items: ['left'] },
];
const undo = moves.map((m) => ({ batch: 'receipt-' + m.plan, items: m.items }));

describe('A shared review across rooms', () => {
  it.each(['careFolderChoice', 'careProtectedChoice'] as const)('withdraws reviewed evidence on revoking %s', async (key) => {
    const { run } = await open();
    settings[key] = true;
    expect(run.stage.value).toBe('results');
    run.review();
    expect(run.stage.value).toBe('review');
    settings[key] = false;
    expect(run.stage.value).toBe('results');
    expect(run.data.value).toEqual({
      storage: null,
      performance: null,
      maintenance: null,
      recovery: { batches: [], unavailable: 0 },
    });
    expect(run.keys.value).toEqual([]);
    await run.apply();
    expect(requestFor('careApply')).toEqual([]);
  });

  it('applies only the reviewed Hidden Space group even when another group was selected', async () => {
    const { run, plan, view } = await open();
    plan.review([pkg.id]);
    await nextTick();
    expect(view.findAll('[data-testid=sc-check-item]')).toHaveLength(1);
    expect(run.amount.value).toBe(0);
    expect(run.keys.value).toEqual([script.id]);
    await view.get('[data-testid=sc-check-item]').setValue(true);
    const move = run.apply();
    await nextTick();
    expect(view.get('[aria-label="Files in this plan"]').text()).not.toContain(script.name);
    await move;
    expect(requestFor('careApply')).toEqual([{ plan: 'cache', items: [pkg.id] }]);
  });

  it('keeps receipt order for Undo when one deletion stops and another item was excluded', async () => {
    const { run, plan, change } = await open();
    plan.toggle('cleanup-' + pkg.source);
    run.review();
    run.confirmed.value = true;
    await run.apply();
    change({ busy: false });
    settings.careIgnored = [pkg.source];
    const batch = 'receipt-cache';
    call.mockImplementation(async (name, args) => {
      if (name === 'careDiscardCache') return receipt(args, 'stopped');
      if (name === 'careRecovery') return { batches: [{ batch, cache: true, when: 1, items: [script, pkg] }], unavailable: 0 };
      return answer(name, args);
    });
    await run.finish(0, 'discard', 'CONFIRM');
    change({ busy: false });
    expect(requestFor('careDiscardCache')).toEqual([{ batch, items: [script.id], confirmation: 'CONFIRM' }]);
    await run.restoreAll();
    expect(requestFor('careRestore')).toEqual([{ batch, items: [script.id, pkg.id] }]);
    expect(run.parts.value[0]?.restored).toEqual([script, pkg]);
  });

  it('keeps excluded items held and never expands a pending permanent deletion', async () => {
    const { run, plan, view, change } = await open();
    plan.toggle('cleanup-' + pkg.source);
    run.review();
    run.confirmed.value = true;
    await run.apply();
    change({ busy: false });
    settings.careIgnored = [pkg.source];
    await nextTick();
    await view.get('[data-testid=sc-check-delete]').trigger('click');
    expect(view.find('[data-testid=sc-check-delete-word]').exists()).toBe(false);
    settings.careIgnored = [];
    await view.get('[data-testid=sc-check-delete-confirm]').trigger('click');
    expect(requestFor('careDiscardCache')).toEqual([]);
    settings.careIgnored = [pkg.source];
    await view.get('[data-testid=sc-check-delete]').trigger('click');
    await view.get('[data-testid=sc-check-delete-confirm]').trigger('click');
    await flushPromises();
    expect(requestFor('careDiscardCache')).toEqual([{ ...undo[0], confirmation: 'CONFIRM' }]);
    expect(run.parts.value[0]?.moved).toEqual([pkg]);
  });

  it('keeps build outputs separate from deletable caches and honours the exact reviewed IDs', async () => {
    const { plan, run, view, change } = await open();
    expect(run.keys.value).not.toContain('build');
    expect(plan.add('project', group('builds', bytecode), ['build'])).toBe(true);
    run.review();
    run.confirmed.value = true;
    await run.apply();
    expect(requestFor('careApply')).toEqual([moves[0], { plan: 'builds', items: ['build'] }]);
    change({ busy: false });
    await nextTick();
    await run.finish(1, 'discard', 'DELETE');
    expect(requestFor('careDiscardCache')).toEqual([]);
    expect(view.findAll('[data-testid=sc-check-delete]')).toHaveLength(1);
    await run.finish(1, 'restore', '');
    expect(requestFor('careRestore')).toEqual([{ batch: 'receipt-builds', items: ['build'] }]);
  });
  it('asks again for closed apps when a file joins the selection, also under a name that was covered', async () => {
    const { plan, run } = await open();
    expect(plan.add('leftovers', group('old', leftover), ['left'])).toBe(true);
    run.confirmed.value = true;
    const before = run.toClose.value;
    expect(plan.add('copies', group('personal', copy), ['copy'])).toBe(true);
    expect(run.toClose.value).toEqual(before);
    expect(run.confirmed.value).toBe(false);
    run.confirmed.value = true;
    run.keys.value = run.keys.value.filter((id) => id !== 'copy');
    expect(run.confirmed.value).toBe(true);
  });

  it('says what left Recovery in another room since the move and keeps the date that was promised', async () => {
    const before = settings.careAutoReleaseDays;
    settings.careAutoReleaseDays = 7;
    try {
      const { run, view, change, front } = await open();
      const dated = { ...script, releases: true };
      run.data.value = { ...run.data.value, cleanup: group('cache', dated, pkg, thumbnail) };
      run.keys.value = ['script', 'archive', 'preview'];
      run.review();
      run.confirmed.value = true;
      await run.apply();
      await flushPromises();
      change({ busy: false });
      const text = () => view.get('[data-testid=sc-receipt]').text();
      const year = String(new Date(Date.now() + 7 * 86_400_000).getFullYear());
      expect(text()).toContain('Automatic release can delete what rebuilds itself from');
      expect(text()).toContain(year);
      settings.careAutoReleaseDays = 30;
      const expires = new Date(2031, 4, 6, 12).getTime();
      const batch = { batch: 'receipt-cache', cache: true, when: 1, expires, items: [dated] };
      const real = call.getMockImplementation()!;
      let unavailable = 1;
      call.mockImplementation(async (name, args) =>
        name === 'careRecovery' ? { batches: [batch], unavailable, released: 0 } : real(name, args),
      );
      const look = async () => {
        front.value = false;
        await flushPromises();
        front.value = true;
        await flushPromises();
      };
      await look();
      expect(text(), 'an unreadable file is no proof that it is gone').not.toContain('No longer in Recovery');
      unavailable = 0;
      await look();
      expect(text()).toContain('2031');
      expect(text()).toContain('No longer in Recovery');
      expect(text()).toContain('held in Recovery');
      await view.get('[data-testid=sc-check-undo]').trigger('click');
      await flushPromises();
      expect(requestFor('careRestore')).toEqual([{ batch: 'receipt-cache', items: ['script'] }]);
      expect(view.find('[data-testid=sc-check-undo]').exists()).toBe(false);
    } finally {
      settings.careAutoReleaseDays = before;
    }
  });

  it.each(['skipped', 'unverified'])('sends the person to Recovery when the only undo ends as %s', async (status) => {
    const { run, view, change } = await open();
    run.keys.value = ['script'];
    run.review();
    run.confirmed.value = true;
    await run.apply();
    await flushPromises();
    change({ busy: false });
    await nextTick();
    const real = call.getMockImplementation()!;
    call.mockImplementation(async (name, args) => (name === 'careRestore' ? receipt(args, status) : real(name, args)));
    await view.get('[data-testid=sc-check-undo]').trigger('click');
    await flushPromises();
    expect(requestFor('careRestore')).toHaveLength(1);
    expect(view.text()).toContain('Open Recovery to see what is held');
    expect(view.text()).not.toContain('Nothing was moved');
    expect(view.text()).not.toContain('The move could not be verified');
  });

  it('finds a move with a lost reply by its unique reviewed IDs, never by the newest batch', async () => {
    const { run, change, view } = await open();
    run.review();
    run.confirmed.value = true;
    const batch = { batch: 'actual', cache: true, when: 1, items: [{ ...script, discardable: false }] };
    const unrelated = { ...batch, batch: 'newer', when: 2, items: [{ ...script, id: 'different' }] };
    call.mockImplementation(async (name, args) => {
      if (name === 'careApply') throw new Error('lost reply');
      if (name === 'careRecovery') return { batches: [unrelated, batch], unavailable: 1 };
      return answer(name, args);
    });
    await run.apply();
    change({ busy: false });
    await nextTick();
    expect(run.parts.value[0]?.moved).toEqual([script]);
    expect(run.parts.value[0]?.failed).toEqual([]);
    expect(view.find('[data-testid=sc-check-delete]').exists()).toBe(false);
    await run.restoreAll();
    expect(requestFor('careRestore')).toEqual([{ batch: 'actual', items: ['script'] }]);
  });

  it('rechecks an unverified move, rejects ambiguous batches and never changes a known batch', async () => {
    const { run, change } = await open();
    run.review();
    run.confirmed.value = true;
    const batch = { batch: 'receipt-cache', cache: true, when: 1, items: [script] };
    const other = { ...batch, batch: 'other' };
    let batches = [other];
    call.mockImplementation(async (name, args) => {
      if (name === 'careApply') return receipt(args, 'unverified');
      if (name === 'careRecovery') return { batches, unavailable: 0 };
      return answer(name, args);
    });
    await run.apply();
    change({ busy: false });
    for (const invalid of [
      [other],
      [batch, batch],
      [{ ...batch, items: [script, script] }],
      [{ ...batch, items: [{ ...script, bytes: 99 }] }],
    ]) {
      batches = invalid;
      await run.lookAgain();
      expect(run.parts.value[0]?.moved).toEqual([]);
    }
    batches = [batch];
    await run.lookAgain();
    expect(run.parts.value[0]?.moved).toEqual([script]);
    await run.restoreAll();
    expect(requestFor('careRestore')).toEqual([undo[0]]);
  });

  it('ignores a late reading from before a refused Undo and retries a failed Recovery check', async () => {
    const { run, change } = await open();
    run.review();
    run.confirmed.value = true;
    await run.apply();
    change({ busy: false });
    let done!: () => void;
    call.mockImplementationOnce(() => new Promise((resolve) => (done = () => resolve({ batches: [], unavailable: 0 }))));
    const earlier = run.lookAgain();
    call.mockResolvedValueOnce(receipt(undo[0]!, 'conflict'));
    await run.restoreAll();
    done();
    await earlier;
    expect(run.parts.value[0]?.moved).toEqual([script]);
    change({ busy: false });
    call.mockRejectedValueOnce(new Error('interrupted')).mockRejectedValueOnce(new Error('unavailable'));
    await run.restoreAll();
    expect(run.parts.value[0]?.moved).toEqual([]);
    expect(run.parts.value[0]?.failed).toEqual([script]);
    call.mockResolvedValueOnce({ batches: [{ batch: 'receipt-cache', cache: true, when: 1, items: [script] }], unavailable: 0 });
    await run.lookAgain();
    expect(run.parts.value[0]?.moved).toEqual([script]);
    expect(run.parts.value[0]?.failed).toEqual([]);
  });

  it.each(['skipped', 'unverified', 'wrong batch', 'lost reply'])(
    'keeps Undo for a held item after %s on restore',
    async (status) => {
      const { run, change, view } = await open();
      run.review();
      run.confirmed.value = true;
      await run.apply();
      change({ busy: false });
      const batch = { batch: 'receipt-cache', cache: true, when: 1, items: [script] };
      call.mockImplementation(async (name, args) => {
        if (name === 'careRecovery') return { batches: [batch], unavailable: 0 };
        if (name !== 'careRestore') return answer(name, args);
        if (status === 'lost reply') throw new Error('no reply');
        return status === 'wrong batch'
          ? { ...receipt({ ...args, batch: 'other' }, 'restored'), availableBefore: 1000000, availableAfter: 9000000 }
          : receipt(args, status);
      });
      await run.restoreAll();
      expect(view.find('[data-testid=sc-check-undo]').exists()).toBe(true);
      expect(view.text()).not.toContain('more free space measured');
      const part = run.parts.value[0]!;
      expect([part.moved, part.failed, part.skipped, part.restored]).toEqual([[script], [], [], []]);
      change({ busy: false });
      call.mockResolvedValueOnce(receipt(undo[0]!, 'restored'));
      await run.restoreAll();
      expect([part.moved, part.restored, part.left.size]).toEqual([[], [script], 0]);
    },
  );

  it.each([true, false])('keeps only items still held after a lost deletion reply (excluded file held: %s)', async (held) => {
    const { run, change } = await open();
    run.keys.value = ['script', 'archive'];
    run.review();
    run.confirmed.value = true;
    await run.apply();
    change({ busy: false });
    settings.careIgnored = [pkg.source];
    const batch = { batch: 'receipt-cache', cache: true, when: 1, items: held ? [script, pkg] : [script] };
    call.mockRejectedValueOnce(new Error('lost reply')).mockResolvedValueOnce({ batches: [batch], unavailable: 0 });
    await run.finish(0, 'discard', 'CONFIRM');
    expect(requestFor('careDiscardCache')).toEqual([{ ...undo[0], confirmation: 'CONFIRM' }]);
    change({ busy: false });
    await run.restoreAll();
    expect(requestFor('careRestore')).toEqual([{ batch: batch.batch, items: held ? ['script', 'archive'] : ['script'] }]);
  });

  it('does not expand an open Trash confirmation when Recovery verifies another copy', async () => {
    const { run, change, plan, view } = await open();
    run.keys.value = [];
    plan.add('copies', group('personal', copy, other), ['copy', 'other']);
    run.confirmed.value = true;
    const batch = { batch: 'receipt-personal', cache: false, when: 1, items: [copy, other] };
    await run.apply();
    change({ busy: false });
    call
      .mockRejectedValueOnce(new Error('lost reply'))
      .mockResolvedValueOnce({ batches: [{ ...batch, items: [copy] }], unavailable: 1 });
    await run.finish(0, 'trash', '');
    change({ busy: false });
    await nextTick();
    await view.get('[data-testid=sc-check-trash]').trigger('click');
    call.mockResolvedValueOnce({ batches: [batch], unavailable: 0 });
    await run.lookAgain();
    await view.get('[data-testid=sc-trash-confirm]').trigger('click');
    expect(requestFor('careTrashItems')).toEqual([{ batch: batch.batch, items: ['copy', 'other'] }]);
    expect(run.parts.value[0]?.moved).toEqual([copy, other]);
  });

  it('requires a new project preview when its consent expires', async () => {
    vi.useFakeTimers();
    const { plan, run } = await open();
    expect(plan.add('project', group('builds', bytecode), ['build'])).toBe(true);
    await vi.advanceTimersByTimeAsync(freshness);
    run.review();
    run.confirmed.value = true;
    await run.apply();
    expect(requestFor('careApply')).not.toContainEqual({ plan: 'builds', items: ['build'] });
    expect(requestFor('careDismiss')).toContainEqual({ plan: 'builds' });
  });
  it('shows all four sources before a single confirmation and waits until all four restores finish to refresh', async () => {
    const { view, run, combine, change, refreshes } = await open();
    expect(run.keys.value).toEqual(['script']);
    combine();
    await nextTick();
    expect(run.amount.value).toBe(140);
    run.review();
    await nextTick();
    const marked = view.findAll('.group.marked').map((g) => g.text());
    expect(marked).toHaveLength(4);
    for (const file of [script, web, copy, leftover]) expect(marked.some((text) => text.includes(file.source))).toBe(true);
    expect(view.get('[data-testid=sc-confirm-keeper]').text()).toBe('Keep Original');
    expect(view.findAll('[data-testid=sc-check-closed]')).toHaveLength(1);
    const apply = view.get('[data-testid=sc-check-apply]');
    expect(apply.attributes('disabled')).toBeDefined();
    await run.apply();
    expect(requestFor('careApply')).toEqual([]);
    await view.get('[data-testid=sc-check-closed]').setValue(true);
    await apply.trigger('click');
    await flushPromises();
    expect(requestFor('careApply')).toEqual(moves);
    expect(view.findAll('[data-testid=sc-check-delete]')).toHaveLength(2);
    expect(view.findAll('[data-testid=sc-check-undo]')).toHaveLength(4);
    expect(refreshes).toEqual([0]);
    change({ busy: false });
    await nextTick();
    await view
      .findAll('button')
      .find((b) => b.text() === 'Undo all moves')!
      .trigger('click');
    await flushPromises();
    expect(requestFor('careRestore')).toEqual(undo);
    expect(refreshes).toEqual([0, 4]);
    expect(view.findAll('[data-testid=sc-check-undo]')).toHaveLength(0);
    expect(run.parts.value.map((p) => p.restored.length)).toEqual([1, 1, 1, 1]);
    expect(requestFor('careDiscardCache')).toEqual([]);
  });
  it('rejects duplicate, unknown and protected additions and cannot expand a chosen personal subset', async () => {
    const { plan, run } = await open();
    const duplicate = { ...copy, id: script.id };
    expect(plan.add('copies', group('copy', duplicate), [script.id])).toBe(false);
    expect(plan.add('copies', group('copy', copy), ['missing'])).toBe(false);
    expect(plan.add('leftovers', group('protected', thumbnail), [thumbnail.id])).toBe(false);
    expect(run.amount.value).toBe(script.bytes);
    expect(plan.add('copies', group('copy', copy, other), [copy.id])).toBe(true);
    expect(plan.add('copies', group('another', other), [other.id])).toBe(false);
    const key = plan.groups.value.find((g) => g.kind === 'copies')!.key;
    plan.toggle(key);
    expect(run.keys.value).toEqual([script.id]);
    plan.toggle(key);
    expect(run.keys.value).toEqual([script.id, copy.id]);
    // The selection and its confirmation share one screen, so a group can still be taken out there.
    run.review();
    plan.toggle(key);
    expect(run.amount.value).toBe(script.bytes);
  });
  it('requires fresh confirmation after changing scope or ignoring a source', async () => {
    const { run, combine, change } = await open();
    combine();
    run.review();
    run.confirmed.value = true;
    change({ folder: { name: 'Another folder', grant: 'other' } });
    await nextTick();
    expect(run.confirmed.value).toBe(false);
    await run.apply();
    run.review();
    run.confirmed.value = true;
    settings.careIgnored = ['Firefox'];
    await nextTick();
    expect(run.confirmed.value).toBe(false);
    expect(run.keys.value).toEqual(['script', 'copy', 'left']);
    await run.apply();
    expect(requestFor('careApply')).toHaveLength(0);
    run.review();
    run.confirmed.value = true;
    await run.apply();
    expect(requestFor('careApply')).toEqual([moves[0], moves[2], moves[3]]);
  });
  it('keeps the selection while ageing a review and blocks an old personal copy grant', async () => {
    vi.useFakeTimers();
    const { run, combine } = await open();
    combine();
    run.review();
    run.confirmed.value = true;
    await vi.advanceTimersByTimeAsync(freshness);
    expect(run.aged.value).toBe(true);
    expect(run.confirmed.value).toBe(false);
    expect(run.amount.value).toBe(140);
    await run.apply();
    expect(requestFor('careApply')).toEqual([]);
    run.review();
    run.confirmed.value = true;
    await run.apply();
    expect(requestFor('careApply')).not.toContainEqual(moves[2]);
    expect(requestFor('careDismiss')).toContainEqual({ plan: 'personal' });
    expect(run.parts.value.find((p) => p.kind === 'copies')?.skipped).toEqual([copy]);
  });
  it('sends each move once although Apply was pressed twice', async () => {
    const { run, combine } = await open();
    combine();
    let done!: (report: CareResult) => void;
    call.mockImplementationOnce(
      () =>
        new Promise<CareResult>((resolve) => {
          done = resolve;
        }),
    );
    run.review();
    run.confirmed.value = true;
    const move = run.apply();
    await run.apply();
    done(receipt(moves[0]!, 'moved'));
    await move;
    expect(requestFor('careApply')).toEqual(moves);
    expect(run.parts.value.map((p) => p.moved.length)).toEqual([1, 1, 1, 1]);
  });
  it('restores only verified outcomes after a denial or a mismatched reply and reports a conflict separately', async () => {
    const { view, run, combine, change } = await open();
    combine();
    call.mockImplementation(async (name, args) => {
      if (name === 'careApply' && args.plan === 'cache') throw new Error('permission denied at private-location');
      if (name === 'careApply' && args.plan === 'browser') return receipt({ items: ['other'], plan: args.plan }, 'moved');
      if (name === 'careRestore' && args.batch === 'receipt-personal') return receipt(args, 'conflict');
      return answer(name, args);
    });
    run.review();
    run.confirmed.value = true;
    await run.apply();
    expect(run.parts.value.map((p) => p.failed.length)).toEqual([1, 1, 0, 0]);
    change({ busy: false });
    await run.restoreAll();
    expect(requestFor('careRestore')).toEqual(undo.slice(2));
    // A taken name leaves the copy in Recovery, so undo is still offered.
    expect(run.parts.value[2]?.moved).toEqual([copy]);
    expect(view.text()).toContain('Another file has that name now');
    expect(run.parts.value[3]?.restored).toEqual([leftover]);
    expect(JSON.stringify(run.parts.value)).not.toContain('private-location');
  });
  it('never offers final deletion for copies and leftovers and rechecks exceptions for caches', async () => {
    const { run, combine, change } = await open();
    combine();
    run.review();
    run.confirmed.value = true;
    await run.apply();
    change({ busy: false });
    settings.careIgnored = ['Firefox'];
    await nextTick();
    await run.finish(0, 'discard', 'delete');
    for (const i of [1, 2, 3]) await run.finish(i, 'discard', 'DELETE');
    expect(requestFor('careDiscardCache')).toEqual([]);
    expect(run.parts.value.map((p) => p.moved.length)).toEqual([1, 1, 1, 1]);
    await run.finish(0, 'discard', 'DELETE');
    expect(requestFor('careDiscardCache')).toEqual([{ ...undo[0], confirmation: 'DELETE' }]);
    expect(run.parts.value[0]?.discarded).toEqual([script]);
  });

  it('moves copies, leftovers and project builds to Trash from the results screen and offers Open Trash', async () => {
    const { plan, view, run, combine, change } = await open();
    combine();
    expect(plan.add('project', group('builds', bytecode), ['build'])).toBe(true);
    run.review();
    run.confirmed.value = true;
    await run.apply();
    change({ busy: false });
    await nextTick();
    const trashButtons = view.findAll('[data-testid=sc-check-trash]');
    expect(trashButtons).toHaveLength(3);
    call.mockImplementation(async (name, args) => {
      if (name === 'careTrashItems') return receipt(args, 'trashed');
      return answer(name, args);
    });
    await trashButtons[0]!.trigger('click');
    await nextTick();
    const dialog = view.get('[role="dialog"]');
    expect(dialog.text()).toContain('empty');
    await dialog.get('[data-testid=sc-trash-confirm]').trigger('click');
    await flushPromises();
    expect(requestFor('careTrashItems')).toEqual([{ batch: 'receipt-personal', items: ['copy'] }]);
    expect(view.text()).toContain('empty');
    change({ busy: false });
    await nextTick();
    await view.get('[data-testid=sc-open-trash]').trigger('click');
    await flushPromises();
    expect(call).toHaveBeenCalledWith('careOpenTrash');
  });

  it('uses one confirm button for compiled scripts and browser caches and keeps typed DELETE for package downloads', async () => {
    const { plan, view, run, change } = await open();
    // Select compiled script (already selected), npm package download, and Firefox browser cache.
    const browser = plan.groups.value.find((g) => g.kind === 'privacy')!;
    plan.toggle(browser.key);
    run.review();
    run.confirmed.value = true;
    await run.apply();
    change({ busy: false });
    await nextTick();
    // The headline names what happened. It never calls the size of the files freed space.
    expect(view.get('[data-testid=sc-check-finished]').text()).toBe('40 B moved to Recovery');

    // Browser cache (part 1) and compiled script (part 0) need one confirm button, no typed DELETE.
    await view.findAll('[data-testid=sc-check-delete]')[0]!.trigger('click');
    await nextTick();
    expect(view.find('[data-testid=sc-check-delete-word]').exists()).toBe(false);
    expect(view.get('[data-testid=sc-check-delete-confirm]').attributes('disabled')).toBeUndefined();
    await view.get('[data-testid=sc-check-delete-confirm]').trigger('click');
    await flushPromises();
    expect(requestFor('careDiscardCache')).toEqual([{ batch: 'receipt-cache', items: ['script'], confirmation: 'CONFIRM' }]);

    change({ busy: false });
    await nextTick();
    await view.get('[data-testid=sc-check-delete]').trigger('click');
    await nextTick();
    expect(view.find('[data-testid=sc-check-delete-word]').exists()).toBe(false);
    await view.get('[data-testid=sc-check-delete-confirm]').trigger('click');
    await flushPromises();
    expect(requestFor('careDiscardCache')).toEqual([
      { batch: 'receipt-cache', items: ['script'], confirmation: 'CONFIRM' },
      { batch: 'receipt-browser', items: ['page'], confirmation: 'CONFIRM' },
    ]);

    // Package download still requires typing DELETE.
    const second = await open();
    const pkgGroup = second.plan.groups.value.find((g) => g.name === 'npm downloads')!;
    second.plan.toggle(pkgGroup.key);
    second.run.review();
    second.run.confirmed.value = true;
    await second.run.apply();
    second.change({ busy: false });
    await nextTick();
    await second.view.get('[data-testid=sc-check-delete]').trigger('click');
    await nextTick();
    expect(second.view.find('[data-testid=sc-check-delete-word]').exists()).toBe(true);
    expect(second.view.get('[data-testid=sc-check-delete-confirm]').attributes('disabled')).toBeDefined();
    await second.view.get('[data-testid=sc-check-delete-word]').setValue('DELETE');
    expect(second.view.get('[data-testid=sc-check-delete-confirm]').attributes('disabled')).toBeUndefined();
    await second.view.get('[data-testid=sc-check-delete-confirm]').trigger('click');
    await flushPromises();
    expect(call).toHaveBeenLastCalledWith('careDiscardCache', {
      batch: 'receipt-cache',
      items: ['script', 'archive'],
      confirmation: 'DELETE',
    });
  });
});
