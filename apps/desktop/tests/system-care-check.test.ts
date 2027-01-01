import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils';
import { cacheTotal, eligibleRows, findings, keyFor, recoveryTotal, summarise, verdict } from '@/lib/system-care/check';
import { needsTypedDelete } from '@/lib/system-care/cleanup/impact';
import { useCareRun } from '@/lib/system-care/careRun';
import CareCheck from '@/components/system-care/CareCheck.vue';
import type { CareItem } from '@/bindings/CareItem';
import type { CarePlan } from '@/bindings/CarePlan';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { background } from '@/lib/system-care/maintenance/background';
import { settings } from '@/lib/store';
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
const sample: CareItem = { id: 'a', source: 'npm downloads', name: 'Package cache', bytes: 1024, keeper: null, modified: 123 };
const web: CareItem = { ...sample, id: 'b', name: 'Page data', source: 'Firefox · profile 1' };
const plan = (item: CareItem): CarePlan => ({
  plan: 'plan-' + item.id,
  items: [item],
  skipped: 0,
  limited: false,
  sources: [{ name: item.source, status: 'Checked', count: 1 }],
});
const open = () => mount(CareCheck, { props: { context, enabled: true } });
function reply(name: string, args: { browser?: boolean; plan?: string } = {}) {
  if (name === 'careCaches') return plan(args.browser ? web : sample);
  if (name === 'careApps') throw new Error('inaccessible');
  if (name === 'careApply') {
    if (args.plan === 'plan-a') throw new Error('old plan');
    return { batch: 'batch-b', outcomes: [{ ...web, status: 'moved' }] };
  }
  if (name === 'careRestore') return { batch: 'batch-b', outcomes: [{ ...web, status: 'restored' }] };
  if (name === 'careRecovery') return { batches: [], unavailable: 0, released: 0 };
  return null;
}
enableAutoUnmount(afterEach);
beforeEach(() => {
  call.mockReset().mockImplementation(async (...args) => reply(args[0], args[1]));
  settings.keepCareTotals = false;
  settings.careIgnored = [];
  settings.careTotals = [];
});
afterEach(() => {
  vi.useRealTimers();
  delete settings.careWarningChoice;
  background.value = null;
  settings.keepCareTotals = false;
  settings.careIgnored = [];
  settings.careTotals = [];
});
describe('Care Check', () => {
  it('asks once about an open program, and again when another one started', async () => {
    const gradle: CareItem = { ...sample, source: 'Gradle build cache', open: ['Java'] };
    const asked = { batch: '', outcomes: [{ id: 'a', name: gradle.name, bytes: 1024, status: 'ask', open: ['Java'] }] };
    let questions = 2;
    call.mockImplementation(async (name, args) => {
      if (name === 'careCaches') return args.browser ? { ...plan(web), items: [] } : plan(gradle);
      if (name === 'careApply') return questions-- > 0 ? asked : { batch: 'batch-a', outcomes: [{ ...gradle, status: 'moved' }] };
      return reply(name, args);
    });
    const w = open();
    const press = async (id: string) => {
      await w.get(`[data-testid=${id}]`).trigger('click');
      await flushPromises();
    };
    await press('sc-start-check');
    await press('sc-check-cleanup');
    expect(w.get('[data-testid=sc-open-program]').text()).toContain(
      'Java is open. If Gradle is building something now, wait until it has finished.',
    );
    expect(w.get<HTMLInputElement>('[data-testid=sc-check-item]').element.checked).toBe(false);
    await w.get('[data-testid=sc-check-item]').setValue(true);
    // Nothing has to be closed, so the only question is whether something is installing.
    expect(w.find('[data-testid=sc-check-closed]').exists()).toBe(false);
    await press('sc-check-apply');
    expect(w.get('[data-testid=sc-idle-question]').text()).not.toContain('Another program started');
    await press('sc-idle-yes');
    expect(w.get('[data-testid=sc-idle-question]').text()).toContain('Another program started');
    await press('sc-idle-yes');
    expect(call.mock.calls.filter(([name]) => name === 'careNothingInstalling')).toEqual([
      ['careNothingInstalling', { programs: ['Java'] }],
      ['careNothingInstalling', { programs: ['Java'] }],
    ]);
    expect(w.get('[data-testid=sc-check-outcome]').text()).toContain('1 held');
  });
  it('shows a build folder while Node is open, leaves it unselected and asks whether anything is building', async () => {
    const build: CareItem = { ...sample, source: 'Project builds · demo', open: ['Node', 'Java'] };
    const asked = { batch: '', outcomes: [{ id: 'a', name: build.name, bytes: 1024, status: 'ask', open: ['Node', 'Java'] }] };
    let questions = 1;
    call.mockImplementation(async (name, args) => {
      if (name === 'careCaches') return args.browser ? { ...plan(web), items: [] } : plan(build);
      if (name === 'careApply') return questions-- > 0 ? asked : { batch: 'batch-a', outcomes: [{ ...build, status: 'moved' }] };
      return reply(name, args);
    });
    const w = open();
    const press = async (id: string) => {
      await w.get(`[data-testid=${id}]`).trigger('click');
      await flushPromises();
    };
    await press('sc-start-check');
    await press('sc-check-cleanup');
    expect(w.get('[data-testid=sc-open-program]').text()).toContain(
      'Node is open. If it is building or installing something now, wait until it has finished.',
    );
    expect(w.get<HTMLInputElement>('[data-testid=sc-check-item]').element.checked).toBe(false);
    await w.get('[data-testid=sc-check-item]').setValue(true);
    await press('sc-check-apply');
    expect(w.get('[data-testid=sc-idle-question]').text()).toContain('Java is open.');
    expect(w.get('[data-testid=sc-idle-yes]').text()).toBe('Nothing is building or installing');
    await press('sc-idle-yes');
    expect(call.mock.calls.filter(([name]) => name === 'careNothingInstalling')).toEqual([
      ['careNothingInstalling', { programs: ['Node', 'Java'] }],
    ]);
    expect(w.get('[data-testid=sc-check-outcome]').text()).toContain('1 held');
  });
  it.each([true, false])('offers workspace warnings only once and respects the answer %s', async (yes) => {
    const prior = {
      settings: { enabled: false, minimumGiB: 2, cpuPercent: 90, quiet: false, mainsOnly: false, intervalMinutes: 5 },
      running: false,
      error: false,
      revision: 1,
    };
    call.mockImplementation(async (name, args) => {
      if (name === 'careMonitor') return prior;
      if (name === 'careSetMonitor') return { ...prior, revision: 2, running: true, settings: args.settings };
      return reply(name, args);
    });
    const w = open();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    expect(w.get('[data-testid=sc-check-privacy]').text()).toContain('1 browser checked');
    expect(w.get('[data-testid=sc-check-cleanup]').text()).not.toContain('Nothing worth cleaning');
    const question = w.get('[data-testid=sc-warning-choice]');
    expect(call.mock.calls.some((row) => row[0] === 'careSetMonitor')).toBe(false);
    await question.findAll('button')[yes ? 0 : 1]!.trigger('click');
    await flushPromises();
    expect(settings.careWarningChoice).toBe(yes);
    const sent = call.mock.calls.filter((row) => row[0] === 'careSetMonitor');
    expect(sent).toHaveLength(yes ? 1 : 0);
    if (yes) expect(sent[0]![1].settings).toMatchObject({ enabled: true, cpuPercent: 0, minimumGiB: 5 });
    expect(w.find('[data-testid=sc-warning-choice]').exists()).toBe(false);
    expect(call.mock.calls.some((row) => row[0] === 'careApply')).toBe(false);
  });
  it('never counts a repeated selection or offers unverified thumbnails or an ignored profile', () => {
    const data = {
      cleanup: { ...plan(sample), items: [sample, sample, { ...sample, id: 'c', source: 'Thumbnail cache · normal' }] },
      privacy: plan(web),
    };
    expect(
      eligibleRows(data, [keyFor('Firefox · profile 9')])
        .filter((r) => r.allowed)
        .map((r) => r.item.id),
    ).toEqual(['a']);
    expect(eligibleRows(data, []).map((r) => r.safety)).toEqual(['Rebuilds at a cost', 'Protected', 'Rebuilds at a cost']);
  });
  it('keeps failed and incomplete readings distinct from an empty result', () => {
    expect(verdict(findings({}, [], undefined)).title).toBe('Not fully checked');
    expect(cacheTotal({ ...plan(web), limited: true })).toBeNull();
    expect(
      cacheTotal({ ...plan(web), items: [], sources: [{ name: 'Firefox', count: 0, status: 'In use or locked' }] }),
    ).toBeNull();
    expect(recoveryTotal({ batches: [], unavailable: 1, released: 0 })).toBeNull();
    expect(recoveryTotal({ batches: [], unavailable: 0, released: 0 })).toBe(0);
    expect(findings({ privacy: null }, [], false).find((r) => r.id === 'privacy')!.value).toBe('Not fully checked');
  });
  it('does not offer undo for an unreported or mismatched file identifier', () => {
    const result = summarise({ batch: 'c', outcomes: [{ ...sample, id: 'b', status: 'moved' }] }, [sample, web], 'moved');
    expect(result.failed).toEqual([sample, web]);
    expect(result.done).toEqual([]);
  });
  it('stops between two moves and leaves the rest in place', async () => {
    const w = open();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    await w.get('[data-testid=sc-check-cleanup]').trigger('click');
    await w.get('[data-testid=sc-check-item]').setValue(true);
    await w.get('[aria-label="Select Firefox · profile 1"]').setValue(true);
    await w.get('[data-testid=sc-check-closed]').setValue(true);
    const answer = call.getMockImplementation()!;
    let finish!: () => void;
    call.mockImplementation((name: string, args: never) =>
      name === 'careApply'
        ? new Promise((resolve) => (finish = () => resolve({ batch: 'one', outcomes: [{ ...sample, status: 'moved' }] })))
        : answer(name, args),
    );
    await w.get('[data-testid=sc-check-apply]').trigger('click');
    await w.get('[data-testid=sc-moving-stop]').trigger('click');
    // The broker ignores a Stop that does not name the change that runs.
    const { plan: running } = call.mock.calls.find(([name]) => name === 'careApply')![1];
    expect(running).toBeTruthy();
    expect(call).toHaveBeenCalledWith('cancelSystemCare', { id: 'care-moves', change: running });
    finish();
    await flushPromises();
    expect(call.mock.calls.filter(([name]) => name === 'careApply')).toHaveLength(1);
    expect(w.findAll('[data-testid=sc-check-undo]')).toHaveLength(1);
  });
  it('finishes the remaining areas, confirms both sources, and restores only the successful part', async () => {
    const w = open();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    expect(w.findAll('article.result')).toHaveLength(5);
    expect(w.text()).toContain('Fix it');
    expect(w.text()).toContain('Not fully checked');
    await w.get('[data-testid=sc-check-cleanup]').trigger('click');
    expect(w.get('[data-testid=sc-check-apply]').attributes('disabled')).toBeDefined();
    await w.get('[data-testid=sc-check-item]').setValue(true);
    // The broker refuses an open npm itself, so nobody has to say that it is closed.
    expect(w.find('[data-testid=sc-check-closed]').exists()).toBe(false);
    await w.get('[aria-label="Select Firefox · profile 1"]').setValue(true);
    expect(w.get('[data-testid=sc-check-apply]').attributes('disabled')).toBeDefined();
    expect(call.mock.calls.filter(([cmd]) => cmd === 'careApply')).toHaveLength(0);
    await w.get('[data-testid=sc-check-closed]').setValue(true);
    await w.get('[data-testid=sc-check-apply]').trigger('click');
    await flushPromises();
    expect(call.mock.calls.filter(([cmd]) => cmd === 'careApply').map(([, args]) => args.items)).toEqual([['a'], ['b']]);
    expect(w.text()).toContain('1 unverified');
    expect(w.get('[data-testid=sc-receipt]').text()).toContain('Moving frees nothing yet');
    expect(w.findAll('[data-testid=sc-check-undo]')).toHaveLength(1);
    await w.get('[data-testid=sc-check-undo]').trigger('click');
    await flushPromises();
    expect(call).toHaveBeenCalledWith('careRestore', { batch: 'batch-b', items: ['b'] });
    expect(call.mock.calls.some(([cmd]) => cmd === 'careDiscardCache' || cmd === 'setSettings')).toBe(false);
  });
  it('drops a late reply on cancellation and releases its unused plan', async () => {
    let resolve!: (p: CarePlan) => void;
    const waiting = new Promise<CarePlan>((r) => {
      resolve = r;
    });
    call.mockImplementation(async (name, args) => (name === 'careCaches' && !args.browser ? waiting : reply(name, args)));
    const w = open();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    await w.get('[data-testid=sc-stop-check]').trigger('click');
    resolve(plan(sample));
    await flushPromises();
    expect(w.text()).toContain('Check cancelled');
    expect(call).toHaveBeenCalledWith('careDismiss', { plan: 'plan-a' });
    expect(call).toHaveBeenCalledWith('careDismiss', { plan: 'plan-b' });
  });
  it('prevents a stale plan from applying and saves only explicitly enabled aggregate readings', async () => {
    vi.useFakeTimers();
    settings.keepCareTotals = true;
    const w = open();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    expect(settings.careTotals[0]).toEqual({ at: expect.any(Number), caches: 1024, browser: 1024, held: 0 });
    await w.get('[data-testid=sc-check-cleanup]').trigger('click');
    await w.get('[data-testid=sc-check-item]').setValue(true);
    await vi.advanceTimersByTimeAsync(300000);
    expect(w.text()).toContain('out of date');
    expect(call.mock.calls.some(([cmd]) => cmd === 'careApply')).toBe(false);
  });
  it('always leaving a source clears its current selection and keeps the other source available', async () => {
    const w = open();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    await w.get('[data-testid=sc-check-cleanup]').trigger('click');
    await w.get('[data-testid=sc-check-item]').setValue(true);
    await w.get('[data-testid=sc-always-leave]').trigger('click');
    await flushPromises();
    expect(settings.careIgnored).toEqual(['npm downloads']);
    expect(w.find('[aria-label="Select npm downloads"]').exists()).toBe(false);
    expect(w.get('[data-testid=sc-check-apply]').attributes('disabled')).toBeDefined();
    expect(w.get('[aria-label="Select Firefox · profile 1"]').attributes('disabled')).toBeUndefined();
  });

  it('preselects only rebuildable sources and never preselects old installers, project builds or downloads', () => {
    const items: CareItem[] = [
      { id: '1', source: 'VS Code · GPU cache', name: 'shader', bytes: 100, keeper: null, modified: 1 },
      { id: '2', source: 'Go build cache', name: 'obj', bytes: 200, keeper: null, modified: 1 },
      { id: '3', source: 'Old installers', name: 'Downloads / app.dmg', bytes: 300, keeper: null, modified: 1 },
      { id: '4', source: 'Project builds · demo', name: 'demo / node_modules', bytes: 400, keeper: null, modified: 1 },
      { id: '5', source: 'Yarn downloads', name: 'pkg.tgz', bytes: 500, keeper: null, modified: 1 },
    ];
    const rows = eligibleRows({ cleanup: { plan: 'p', items, skipped: 0, limited: false, sources: [] } }, []);
    expect(rows.map((r) => [r.item.source, r.safety])).toEqual([
      ['VS Code · GPU cache', 'Rebuilds itself'],
      ['Go build cache', 'Rebuilds itself'],
      ['Old installers', 'Yours to judge'],
      ['Project builds · demo', 'Yours to judge'],
      ['Yarn downloads', 'Rebuilds at a cost'],
    ]);
  });

  it('lets one installer stay while another one moves', async () => {
    const first: CareItem = { ...sample, id: 'd', name: 'Downloads / First.dmg', source: 'Old installers' };
    const second: CareItem = { ...sample, id: 'e', name: 'Downloads / Second.dmg', source: 'Old installers' };
    call.mockImplementation(async (name, args) =>
      name === 'careFolders' ? { ...plan(first), items: [first, second] } : reply(name, args),
    );
    const w = open();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    await w.get('[data-testid=sc-check-cleanup]').trigger('click');
    const press = (label: string) =>
      w
        .findAll('button')
        .find((b) => b.text() === label)!
        .trigger('click');
    if (w.findAll('button').some((b) => b.text() === 'Individual files')) await press('Individual files');
    await press('Build folders and installers');
    expect(w.text()).toContain('Second.dmg');
    await w.findAll('[data-testid=sc-check-item]')[1]!.setValue(true);
    expect(w.get('[aria-label="Before you confirm"]').text()).toContain('1 item');
  });

  it('keeps whole folders and installers apart, never chooses them, and only moves them to the Trash', async () => {
    const build: CareItem = { ...sample, id: 'c', name: 'demo / node_modules', source: 'Project builds · demo' };
    const installer: CareItem = { ...sample, id: 'd', name: 'Downloads / Example.dmg', source: 'Old installers' };
    const temp: CareItem = { ...sample, id: 'e', name: 'Cache item', source: 'Windows temp files' };
    const logs: CareItem = { ...sample, id: 'f', name: 'Cache item', source: 'App logs' };
    const gpu: CareItem = { ...sample, id: 'g', name: 'Cache item', source: 'VS Code · GPU cache' };
    call.mockImplementation(async (name, args) => {
      if (name === 'careCaches') return args.browser ? null : { ...plan(temp), items: [temp, logs, gpu] };
      if (name === 'careFolders') return { ...plan(build), items: [build, installer] };
      if (name === 'careApply') return { batch: 'batch-c', outcomes: [{ ...build, status: 'moved' }] };
      if (name === 'careTrashItems') return { batch: 'batch-c', outcomes: [{ ...build, status: 'trashed' }] };
      return reply(name, args);
    });
    let run!: ReturnType<typeof useCareRun>;
    mount({
      setup: () => (
        (run = useCareRun(
          () => context,
          () => {},
        )),
        () => null
      ),
    });
    await run.start();
    // Only what rebuilds itself is chosen.
    expect(run.keys.value).toEqual(['g']);
    expect(needsTypedDelete([temp]) && needsTypedDelete([logs])).toBe(true);
    run.keys.value = ['c'];
    run.review();
    run.confirmed.value = true;
    await run.apply();
    expect(run.parts.value.map((p) => p.kind)).toEqual(['folders']);
    await run.finish(0, 'discard', 'DELETE');
    expect(call.mock.calls.some(([name]) => name === 'careDiscardCache')).toBe(false);
    await run.finish(0, 'trash', '');
    expect(call).toHaveBeenCalledWith('careTrashItems', { batch: 'batch-c', items: ['c'] });
    expect(run.parts.value[0]!.trashed.map((i) => i.id)).toEqual(['c']);
  });

  it('needs three actions when the broker can check everything that was suggested', async () => {
    const go: CareItem = { ...sample, source: 'Go build cache' };
    call.mockImplementation(async (name, args) => {
      if (name === 'careCaches') return args.browser ? null : plan(go);
      if (name === 'careApply')
        return {
          batch: 'batch-a',
          availableBefore: 5_000_000,
          availableAfter: 4_000_000,
          outcomes: [{ ...go, status: 'moved' }],
        };
      return reply(name, args);
    });
    const w = open();
    for (const id of ['sc-start-check', 'sc-review-groups', 'sc-check-apply']) {
      if (id === 'sc-check-apply') {
        expect(w.get('[data-testid=sc-check-apply]').text()).toBe('Move 1.02 KB to Recovery');
        expect(w.get('[data-testid=sc-plan-facts]').text()).toContain('Moving frees no space yet');
      }
      await w.get(`[data-testid=${id}]`).trigger('click');
      await flushPromises();
    }
    expect(call.mock.calls.filter(([name]) => name === 'careApply')).toHaveLength(1);
    // The reading of the drive stands beside the size of the files, and neither replaces the other.
    expect(w.get('[data-testid=sc-check-finished]').text()).toBe('1.02 KB moved to Recovery');
    expect(w.get('[data-testid=sc-free-space]').text()).toContain('5 MB before · 4 MB after · 1 MB less');
  });

  it('says why nothing is selected and that keeping everything is fine', async () => {
    const w = open();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    expect(w.get('[data-testid=sc-unsuggested]').text()).toContain('Keeping everything is fine');
    await w.get('[data-testid=sc-review-groups]').trigger('click');
    expect(w.get('[data-testid=sc-unsuggested]').text()).toContain('2 places');
    expect(w.get('[data-testid=sc-check-apply]').attributes('disabled')).toBeDefined();
  });

  it('asks for a new statement when a source of another app is added', async () => {
    const w = open();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    await w.get('[data-testid=sc-review-groups]').trigger('click');
    await w.get('[aria-label="Select Firefox · profile 1"]').setValue(true);
    expect(w.get('[aria-label="Before you confirm"]').text()).toContain('I’ve closed Firefox.');
    await w.get('[data-testid=sc-check-closed]').setValue(true);
    await w.get('[aria-label="Select Firefox · profile 1"]').setValue(false);
    await w.get('[aria-label="Select Firefox · profile 1"]').setValue(true);
    expect(w.get<HTMLInputElement>('[data-testid=sc-check-closed]').element.checked).toBe(false);
  });

  it('says what comes back in the words of the source that was checked', async () => {
    call.mockImplementation(async (name, args) => {
      if (name !== 'careCaches' || args.browser) return reply(name, args);
      const base = plan(sample);
      return { ...base, sources: [{ ...base.sources[0]!, returns: 'npm downloads packages again if needed.' }] };
    });
    const w = open();
    await w.get('[data-testid=sc-start-check]').trigger('click');
    await flushPromises();
    await w.get('[data-testid=sc-review-groups]').trigger('click');
    expect(w.get('.group').text()).toContain('npm downloads packages again if needed.');
  });
});
