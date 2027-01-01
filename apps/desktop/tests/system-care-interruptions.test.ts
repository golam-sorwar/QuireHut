import { computed, h, nextTick, ref, shallowRef } from 'vue';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CareItem } from '@/bindings/CareItem';
import type { CarePlan } from '@/bindings/CarePlan';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { useCareRun } from '@/lib/system-care/careRun';
import { shareCarePlan } from '@/lib/system-care/sharedPlan';
import { freshness } from '@/lib/system-care/maintenance/model';
import { tabVisible } from '@/lib/shortcuts';
import { activeId, running, settings, tabs } from '@/lib/store';
import CareCheck from '@/components/system-care/CareCheck.vue';
import SystemCareView from '@/views/SystemCareView.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const script: CareItem = {
  id: 'script',
  name: 'Script',
  source: 'VS Code · compiled scripts',
  bytes: 10,
  keeper: null,
  modified: 1,
  decision: {
    eligible: true,
    suggested: true,
    destination: 'recovery',
    reversible: true,
    reason: 'Rebuilds.',
    group: 'cache',
    discardable: true,
    typed: false,
  },
};
const page: CareItem = {
  ...script,
  id: 'page',
  name: 'Page',
  source: 'Firefox · profile 1',
  bytes: 30,
  decision: { ...script.decision!, suggested: false, group: 'browser' },
};
const group = (plan: string, item: CareItem): CarePlan => ({
  plan,
  items: [item],
  skipped: 0,
  limited: false,
  sources: [{ name: item.source, status: 'Checked', count: 1 }],
});
type Args = { id: string; browser?: boolean; plan?: string; items?: string[] };
const moved = (args: Args, status = 'moved') => ({
  batch: 'batch-' + args.plan,
  outcomes: args.items!.map((id) => {
    const { name, bytes } = id === 'page' ? page : script;
    return { id, name, bytes, status };
  }),
});
function answer(name: string, args: Args) {
  if (name === 'careCaches') return args.browser ? group('browser', page) : group('cache', script);
  if (name === 'careRecovery') return { batches: [], unavailable: 0, released: 0 };
  if (name === 'careApply') return moved(args);
  return null;
}
const sent = (name: string) => call.mock.calls.filter(([command]) => command === name).map(([, args]) => args as Args);
/** Holds back the answer to one request until the test gives it. */
function holdBack(wanted: (name: string, args: Args) => boolean) {
  const late: { args: Args; give: (value?: unknown) => void; refuse: () => void }[] = [];
  call.mockImplementation((name: string, args: Args) =>
    wanted(name, args)
      ? new Promise((resolve, reject) =>
          late.push({ args, give: (value = answer(name, args)) => resolve(value), refuse: () => reject(new Error('refused')) }),
        )
      : Promise.resolve(answer(name, args)),
  );
  return late;
}
const appCaches = (name: string, args: Args) => name === 'careCaches' && !args.browser;

function open() {
  const context = shallowRef<SystemCareContext>({
    tabId: 'example',
    visible: true,
    revision: 1,
    busy: false,
    error: '',
    folder: null,
    snapshot: null,
  });
  const show = async (visible: boolean) => {
    context.value = { ...context.value, visible };
    await nextTick();
  };
  let run!: ReturnType<typeof useCareRun>;
  const view = mount({
    setup() {
      run = useCareRun(
        () => context.value,
        () => {},
      );
      shareCarePlan(run, () => (run.stage.value = 'review'));
      return () => h(CareCheck, { context: context.value, enabled: true });
    },
  });
  return { view, run, show };
}
async function choose(run: ReturnType<typeof useCareRun>) {
  await run.start();
  run.keys.value = ['script', 'page'];
  run.review();
  run.confirmed.value = true;
}

enableAutoUnmount(afterEach);
beforeEach(() => {
  call.mockReset().mockImplementation(async (name: string, args: Args) => answer(name, args));
  settings.careIgnored = [];
  settings.keepCareTotals = false;
  settings.careFolderChoice = settings.careProtectedChoice = undefined;
});
afterEach(() => {
  vi.useRealTimers();
  tabs.splice(1);
  running.delete('recording');
  activeId.value = 'home';
});

describe('Another tab during Computer Care', () => {
  it('finishes a check that started before the tab was hidden', async () => {
    const late = holdBack(appCaches);
    const { run, show } = open();
    const check = run.start();
    await show(false);
    expect(run.stage.value).toBe('checking');
    expect(sent('cancelSystemCare')).toEqual([]);
    late[0]!.give();
    await check;
    await show(true);
    expect(run.stage.value).toBe('results');
    expect(run.keys.value).toEqual(['script']);
  });

  it('keeps the selection and the open confirmation, and marks a reading that grew old', async () => {
    vi.useFakeTimers();
    const { view, run, show } = open();
    await choose(run);
    const before = run.stage.value;
    await show(false);
    await show(true);
    expect(run.stage.value).toBe(before);
    expect(run.confirmed.value).toBe(true);
    await show(false);
    await vi.advanceTimersByTimeAsync(freshness);
    await show(true);
    expect(run.keys.value).toEqual(['script', 'page']);
    // Closed apps may be open again by now.
    expect(run.confirmed.value).toBe(false);
    expect(view.text()).toContain('out of date');
  });

  it('finishes every group of a confirmed move', async () => {
    const late = holdBack((name, args) => name === 'careApply' && args.plan === 'cache');
    const { run, show } = open();
    await choose(run);
    const move = run.apply();
    await show(false);
    late[0]!.give();
    await move;
    expect(sent('careApply').map((args) => args.plan)).toEqual(['cache', 'browser']);
    expect(run.parts.value.map((part) => part.moved.length)).toEqual([1, 1]);
  });

  it('does not substitute an intermediate measurement for a missing final reading', async () => {
    const late = holdBack((name) => name === 'careApply');
    const { run, view } = open();
    await choose(run);
    const move = run.apply();
    late[0]!.give({ ...moved(late[0]!.args), availableBefore: 100, availableAfter: 120 });
    await flushPromises();
    late[1]!.give({ ...moved(late[1]!.args), availableBefore: 120 });
    await move;
    expect(view.text()).toContain('Free-space change could not be measured.');
  });

  it('keeps a question about an open program until it is answered', async () => {
    let asked = true;
    call.mockImplementation(async (name: string, args: Args) => {
      if (name !== 'careApply' || !asked) return answer(name, args);
      asked = false;
      const result = moved(args, 'ask');
      return { batch: '', question: 'node', outcomes: result.outcomes.map((row) => ({ ...row, open: ['Node'] })) };
    });
    const { view, run, show } = open();
    await choose(run);
    const move = run.apply();
    await flushPromises();
    await show(false);
    await show(true);
    await view.get('[data-testid=sc-idle-yes]').trigger('click');
    await move;
    expect(run.parts.value.map((part) => part.moved.length)).toEqual([1, 1]);
  });

  it('undoes every group after the tab was hidden', async () => {
    const { run, show } = open();
    await choose(run);
    await run.apply();
    call.mockImplementation(async (name: string, args: Args & { batch: string }) =>
      name === 'careRestore' ? { ...moved(args, 'restored'), batch: args.batch } : answer(name, args),
    );
    const undo = run.restoreAll();
    await show(false);
    await undo;
    expect(run.parts.value.map((part) => part.restored.length)).toEqual([1, 1]);
  });
});

describe('What ends Computer Care work', () => {
  it('leaves the next group in place when access is withdrawn or Stop is pressed', async () => {
    for (const end of ['access', 'stop']) {
      settings.careProtectedChoice = true;
      const late = holdBack((name) => name === 'careApply');
      const { run } = open();
      await choose(run);
      const move = run.apply();
      if (end === 'stop') run.stopMoves();
      else settings.careProtectedChoice = false;
      late[0]!.give();
      await flushPromises();
      expect(late).toHaveLength(1);
      await move;
      expect(run.parts.value.map((part) => [part.moved.length, part.skipped.length])).toEqual([
        [1, 0],
        [0, 1],
      ]);
      expect(sent('careDismiss')).toContainEqual({ plan: 'browser' });
      call.mockClear();
    }
  });

  it('sends no move after Stop, even when an answer about an open program is still on its way', async () => {
    const late = holdBack((name) => name === 'careNothingInstalling');
    const held = call.getMockImplementation()!;
    call.mockImplementation((name: string, args: Args) =>
      name === 'careApply'
        ? Promise.resolve({
            batch: '',
            question: 'node',
            outcomes: moved(args, 'ask').outcomes.map((row) => ({ ...row, open: ['Node'] })),
          })
        : held(name, args),
    );
    const { run } = open();
    await choose(run);
    const move = run.apply();
    await flushPromises();
    run.idle.answer(true);
    await flushPromises();
    run.stopMoves();
    late[0]!.give(null);
    await move;
    expect(sent('careApply')).toHaveLength(1);
    expect(run.parts.value.flatMap((part) => [...part.left.values()].map((left) => left.why))).toEqual(['stopped', 'stopped']);
  });

  it('keeps the other rooms when one fails', async () => {
    const late = holdBack(appCaches);
    const { view, run } = open();
    const check = run.start();
    late[0]!.refuse();
    await check;
    await nextTick();
    expect(run.data.value.cleanup).toBeNull();
    expect(run.data.value.privacy?.items).toEqual([page]);
    expect(view.get('[data-testid=sc-check-privacy]').text()).toContain('1 browser checked');
    run.keys.value = [page.id];
    run.review();
    await nextTick();
    await view.get('[data-testid=sc-retry-cleanup]').trigger('click');
    late[1]!.give();
    await flushPromises();
    expect(run.data.value.cleanup?.items).toEqual([script]);
    expect(run.keys.value).toEqual([page.id]);
    expect(sent('careCaches').filter((args) => args.browser)).toHaveLength(1);
    expect(sent('careFolders')).toHaveLength(1);
    expect(view.text()).toContain('Rechecked this group');
    run.confirmed.value = true;
    await run.apply();
    expect(view.get('[data-testid=sc-check-finished]').text()).toContain('moved to Recovery');
    expect(view.text()).not.toContain('Rechecked this group');
  });

  it('never lets a late answer change a new check or keep its plan open', async () => {
    const late = holdBack(appCaches);
    const { run } = open();
    const first = run.start();
    run.leave('stopped');
    const second = run.start();
    late[1]!.give();
    await second;
    late[0]!.give(group('old', { ...script, id: 'old' }));
    await first;
    expect(run.data.value.cleanup?.plan).toBe('cache');
    expect(run.keys.value).toEqual(['script']);
    expect(sent('careDismiss')).toEqual([{ plan: 'browser' }, { plan: 'old' }]);
  });

  it('waits for a recording, says so, and goes on with what is missing', async () => {
    const late = holdBack(appCaches);
    const shown = ref(true);
    const view = mount(SystemCareView, {
      props: { id: 'review' },
      global: { provide: { [tabVisible as symbol]: computed(() => shown.value) } },
    });
    await flushPromises();
    await view.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    running.set('recording', () => true);
    tabs.push({ id: 'recording', kind: 'tool', tool: 'capture', files: [] } as never);
    await nextTick();
    expect(sent('cancelSystemCare')).toContainEqual({ id: late[0]!.args.id });
    late[0]!.refuse();
    await flushPromises();
    expect(view.text()).toContain('Waiting for your export or recording');
    expect(view.find('[data-testid=sc-stop-check]').exists()).toBe(true);
    shown.value = false;
    tabs.splice(1);
    await flushPromises();
    late[1]!.give();
    await flushPromises();
    shown.value = true;
    await nextTick();
    expect(view.find('[data-testid=sc-results]').exists()).toBe(true);
    expect(sent('careCaches').map((args) => args.browser)).toEqual([false, true, false]);
  });
});
