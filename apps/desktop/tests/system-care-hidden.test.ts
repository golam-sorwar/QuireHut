import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { defineComponent, h } from 'vue';
import type { CareFolder } from '@/bindings/CareFolder';
import type { CareHiddenPlace } from '@/bindings/CareHiddenPlace';
import type { CareItem } from '@/bindings/CareItem';
import { useCareRun } from '@/lib/system-care/careRun';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import { reviewAccess } from '@/lib/system-care/review';
import { shareCarePlan, type CareGroup } from '@/lib/system-care/sharedPlan';
import { asRow } from '@/lib/system-care/storage/drive';
import { describe, hiddenAmount, hiddenHeadline, places, towardHiddenGoal } from '@/lib/system-care/storage/hidden';
import { settings } from '@/lib/store';
import HiddenSpace from '@/components/system-care/storage/HiddenSpace.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
beforeEach(() => {
  settings.careFolderChoice = true;
  call.mockResolvedValue(null);
});
afterEach(() => {
  settings.careFolderChoice = undefined;
  vi.resetAllMocks();
});

function place(kind: string, allocated = 1e9, category = 'App data'): CareHiddenPlace {
  return { kind, name: kind, allocated, logical: allocated * 2, files: 1, category };
}

function reading(hidden: CareHiddenPlace[], unknown = 15e9, used = 100e9): CareFolder {
  const sums = new Map<string, number>();
  for (const row of hidden) sums.set(row.category, (sums.get(row.category) ?? 0) + row.allocated);
  const identified = used - unknown;
  const visible = identified - hidden.reduce((n, r) => n + r.allocated, 0);
  sums.set('Documents', visible);
  return {
    capacity: used + 1e9,
    free: 1e9,
    logical: identified * 2,
    allocated: identified,
    files: hidden.length + 1,
    directories: 1,
    linked: 0,
    skipped: 0,
    samePool: null,
    truncated: false,
    space: {
      cacheBytes: 0,
      identified,
      unknown,
      overlap: false,
      additional: null,
      continuing: false,
      reasons: [],
      volumes: [],
      cloud: 0,
      visible,
      hidden,
    },
    rows: [...sums].map(([name, allocated]) => asRow({ name, logical: allocated * 2, allocated, files: 1 })),
  };
}

function editor(kind = 'codeCache', name = 'VS Code') {
  const row = { ...place(kind, 8192, 'App caches'), name: name + ' · compiled scripts', files: 2 };
  const group: CareGroup = {
    key: 'cleanup-' + row.name,
    name: row.name,
    kind: 'cleanup',
    count: row.files,
    bytes: row.logical,
    selected: false,
    picked: 0,
    ids: ['a', 'b'],
    safety: 'Rebuilds itself',
    reviewGroup: 'cache',
    area: kind + '|App caches',
  };
  return { row, group };
}

it('matches compiled scripts by broker area, count and logical bytes, never by display name', () => {
  for (const [kind, name] of [
    ['codeCache', 'VS Code'],
    ['codiumCache', 'VSCodium'],
    ['cursorCache', 'Cursor'],
    ['windsurfCache', 'Windsurf'],
  ] as const) {
    const { row, group } = editor(kind, name);
    expect(describe(row, [group], 'linux')).toMatchObject({
      answer: 'safe',
      action: 'review',
      review: { ids: group.ids, bytes: group.bytes },
      button: 'Review caches',
    });
    expect(describe(row, [{ ...group, selected: true, picked: 2 }], 'windows').button).toBe('Review caches');
    expect(describe({ ...row, name: 'Local label' }, [{ ...group, name: 'Renamed' }], 'macos').action).toBe('review');
    expect(group.selected).toBe(false);
    const mismatches: Partial<CareGroup>[] = [
      { area: undefined },
      { area: 'cache|App caches' },
      { area: kind + '|Local cache' },
      { reviewGroup: undefined },
      { reviewGroup: 'other' },
      { kind: 'leftovers' },
      { safety: 'Protected' },
      { safety: 'Rebuilds at a cost' },
      { bytes: row.allocated },
      { count: 1 },
      { ids: [] },
      { ids: ['one', 'one'] },
      { ids: ['', 'other'] },
      { key: '' },
    ];
    for (const groups of [[], [group, group], ...mismatches.map((change) => [{ ...group, ...change }])]) {
      expect(describe(row, groups, 'macos')).toMatchObject({ answer: 'app', action: 'apps', review: undefined });
    }
    for (const change of [{ files: 0 }, { allocated: 0 }, { allocated: Infinity }, { category: 'Phone backups' }]) {
      expect(describe({ ...row, ...change }, [group], 'macos').review).toBeUndefined();
    }
  }
});

it('answers all three questions for every measured family and keeps broad measurements out of Clean up', () => {
  const { group } = editor();
  const cases = [
    [
      'macos',
      'choice',
      [
        'build',
        'packages',
        'logs',
        'backups',
        'simulators',
        'android',
        'models',
        'languages',
        'extensions',
        'projects',
        'installer',
        'phoneUpdates',
      ],
    ],
    [
      'macos',
      'app',
      [
        'cache',
        'temporary',
        'attachments',
        'docker',
        'vm',
        'messages',
        'mail',
        'photos',
        'media',
        'chat',
        'office',
        'notes',
        'appData',
        'sound',
      ],
    ],
    [
      'macos',
      'leave',
      [
        'system',
        'memory',
        'systemTemp',
        'search',
        'appleAssets',
        'updates',
        'history',
        'other',
        'unknown',
        'futureKind',
        '__proto__',
        'constructor',
      ],
    ],
    ['windows', 'app', ['wsl']],
    ['windows', 'choice', ['windowsOld']],
    ['windows', 'leave', ['windowsInstaller', 'updates']],
    ['linux', 'app', ['flatpak', 'snap']],
    ['linux', 'leave', ['linuxSystem']],
  ] as const;
  for (const [platform, answer, kinds] of cases) {
    for (const kind of kinds) {
      const row = describe({ ...place(kind), name: group.name, logical: group.bytes, files: group.count }, [group], platform);
      expect(row.answer, kind).toBe(answer);
      expect(row.action, kind).not.toBe('review');
      expect(row.review, kind).toBeUndefined();
      for (const field of [row.what, row.effect, row.returns, row.icon, row.button]) expect(field.trim(), kind).not.toBe('');
    }
  }
  expect(describe(place('windowsInstaller'), [], 'windows').effect).toContain('repairs');
  expect(describe(place('phoneUpdates'), [], 'macos').effect).toContain('restore');
  expect(describe(place('sound'), [], 'macos').effect).toContain('project');
});

it('offers a folder only when a fixed location exists and falls back when a platform cannot open a setting', () => {
  for (const folder of [undefined, '', '../private', '/absolute', 'C:\\private', 'path/../file']) {
    expect(describe({ ...place('backups'), folder }, [], 'macos').action).toBe('leave');
  }
  const backups = { ...place('backups'), folder: 'Library/Application Support/MobileSync/Backup' };
  expect(describe(backups, [], 'macos')).toMatchObject({ action: 'folder', button: 'Open backups in Finder' });
  expect(describe(place('messages'), [], 'macos').action).toBe('systemApp');
  expect(describe(place('messages'), [], 'windows').action).toBe('apps');
  expect(describe(place('windowsInstaller'), [], 'windows').action).toBe('settings');
  expect(describe(place('updates'), [], 'macos').action).toBe('leave');
  expect(describe(place('flatpak'), [], 'linux').action).toBe('linux');
  expect(describe(place('linuxSystem'), [], 'windows').action).toBe('leave');
});

it('reconciles allocation exactly, leaves the residual last and applies both strict headline thresholds', () => {
  const drive = reading([place('history', 1e9, 'Projects'), place('projects', 9e9, 'Projects')]);
  const rows = places(drive, [], 'macos');
  expect(rows.map((p) => [p.kind, p.allocated])).toEqual([
    ['projects', 9e9],
    ['history', 1e9],
    ['unknown', 15e9],
  ]);
  expect(hiddenAmount(drive)).toBe(10e9);
  expect(hiddenAmount(drive) + drive.space!.visible! + drive.space!.unknown!).toBe(100e9);
  expect(hiddenHeadline(drive)).toBe(0);
  expect(hiddenHeadline(reading([place('logs', 10e9 + 1)]))).toBe(10e9 + 1);
  expect(hiddenHeadline(reading([place('logs', 20e9)], 0, 500e9))).toBe(0);
  expect(hiddenHeadline(reading([place('logs', 20e9 + 1)], 0, 500e9))).toBe(20e9 + 1);
  expect(places(reading([place('cache', 1e9)], 0), [], 'windows').map((r) => r.kind)).toEqual(['cache']);
});

it('discards stale and malformed overlays without assigning the residual to cleanup', () => {
  expect(hiddenAmount(null)).toBe(0);
  for (const change of [
    { overlap: true },
    { visible: 0 },
    { unknown: null },
    { hidden: undefined },
    { hidden: [place('cache', -1), place('logs', 1e9 + 1)] },
    { hidden: [place('cache', 5e8), place('cache', 5e8)] },
    { hidden: [place('logs', 1e9, 'wrong owner')] },
    { hidden: [place('visible')] },
    { hidden: [place('unknown')] },
    { hidden: [place('cache', NaN)] },
  ]) {
    const drive = reading([place('cache')]);
    Object.assign(drive.space!, change);
    expect(hiddenAmount(drive)).toBe(0);
    expect(places(drive, [], 'macos').map((row) => [row.kind, row.answer])).toEqual([['unknown', 'leave']]);
  }
});

it('ranks safe groups, in-app work and then larger or older choices, excluding protected space and completed goals', () => {
  const { row, group } = editor();
  const drive = reading([
    { ...place('logs', 4e9), modified: 50 },
    { ...place('projects', 4e9), modified: 100 },
    place('packages', 5e9),
    place('mail'),
    place('history', 12e9),
    row,
  ]);
  const rows = places(drive, [group], 'macos');
  expect(towardHiddenGoal(rows, 1e9).map((r) => r.kind)).toEqual(['codeCache', 'mail', 'packages', 'logs', 'projects']);
  expect(towardHiddenGoal(rows, 0)).toEqual([]);
  expect(towardHiddenGoal(rows, -1)).toEqual([]);
  expect(group.selected).toBe(false);
});

function pageProps(drive: CareFolder, initial = '', platform = 'macos', loading = false) {
  const context: SystemCareContext = {
    tabId: 'hidden',
    visible: true,
    revision: 1,
    folder: null,
    busy: false,
    error: '',
    snapshot: { platform } as SystemCareSnapshot,
  };
  return { drive, initial, context, loading, remaining: 0 };
}

function page(...args: Parameters<typeof pageProps>) {
  return mount(HiddenSpace, { props: pageProps(...args) });
}

it('opens only matching cache or package IDs, keeps earlier choices and counts eligible file sizes once', async () => {
  const drive = reading([
    { ...place('packages', 3e9, 'npm cache'), files: 5 },
    place('packages', 2e9, 'pip cache'),
    { ...place('cache', 1e9, 'Local cache'), files: 3 },
  ]);
  const props = pageProps(drive, '', 'linux');
  function item(id: string, source: string, group: NonNullable<CareGroup['reviewGroup']>, area?: string): CareItem {
    return {
      id,
      source,
      name: id,
      bytes: 1e8,
      modified: 1,
      keeper: null,
      decision: {
        eligible: true,
        suggested: false,
        group,
        area,
        destination: 'recovery',
        reason: 'Checked',
        reversible: true,
        discardable: group !== 'other',
        typed: group === 'packages',
      },
    };
  }
  const npm = item('a', 'Registry archives', 'packages', 'packages|npm cache');
  const items = [
    npm,
    { ...npm, id: 'b' },
    { ...npm, id: 'blocked', decision: { ...npm.decision!, eligible: false, reversible: false, discardable: false } },
    { ...npm, id: 'missing', decision: undefined },
    item('c', 'pip downloads', 'packages', 'packages|pip cache'),
    item('d', 'Local previews', 'cache', 'cache|Local cache'),
    item('mixed1', 'Mixed', 'packages', 'packages|npm cache'),
    item('mixed2', 'Mixed', 'packages', 'packages|pip cache'),
    item('unmapped1', 'npm downloads', 'packages', 'packages|npm cache'),
    item('unmapped2', 'npm downloads', 'packages'),
    item('outside', 'Other', 'other'),
  ];
  const browser = item('e', 'Web pages', 'browser', 'cache|Local cache');
  const plan = { sources: [], limited: false, skipped: 0 };
  const open = vi.fn();
  let shared!: ReturnType<typeof shareCarePlan>;
  const w = mount(
    defineComponent({
      setup() {
        const run = useCareRun(() => props.context, vi.fn());
        run.data.value = {
          cleanup: { ...plan, plan: 'files', items },
          privacy: { ...plan, plan: 'web', items: [browser, browser, item('unmapped', 'Chrome · Default', 'browser')] },
        };
        run.stage.value = 'results';
        run.keys.value = ['a', 'outside'];
        shared = shareCarePlan(run, open);
        return () => h(HiddenSpace, props);
      },
    }),
  );
  expect(w.get('h2').text()).toContain('6 GB');
  expect(w.get('.chosen strong').text()).toBe('500 MB');
  expect(w.get('article header').text()).toContain('3 GB on disk');
  expect(w.get('article p').text()).toContain('200 MB in files to review');
  await w.get('[data-testid=sc-hidden-action]').trigger('click');
  expect(shared.run.reviewScope.value).toEqual(['a', 'b']);
  expect(shared.run.selection.value.map((row) => row.item.id)).toEqual(['a']);
  expect(shared.run.keys.value).toEqual(['a', 'outside']);
  await w.findAll('.place')[2]!.trigger('click');
  await w.get('[data-testid=sc-hidden-action]').trigger('click');
  expect(shared.run.reviewScope.value).toEqual(['d', 'e']);
  expect(shared.run.selection.value).toHaveLength(0);
  expect(shared.run.keys.value).toEqual(['a', 'outside']);
  expect(shared.amount.value).toBe(2e8);
  shared.toggle('cleanup-pip downloads');
  expect(shared.amount.value).toBe(3e8);
  expect(shared.run.amount.value).toBe(0);
  shared.review(['blocked']);
  shared.review(['a']);
  shared.review(['a', 'b', 'c']);
  shared.review(['mixed1', 'mixed2']);
  shared.review(['unmapped1', 'unmapped2']);
  shared.review(['unmapped']);
  shared.review(['stale']);
  shared.review([]);
  expect(open).toHaveBeenCalledTimes(2);
  expect(shared.run.reviewScope.value).toEqual(['d', 'e']);
  shared.review();
  expect(shared.run.reviewScope.value).toBeNull();
  expect(shared.run.selection.value.map((row) => row.item.id)).toEqual(['a', 'c', 'outside']);
  expect(call).not.toHaveBeenCalled();
  w.unmount();
});

it('requires an exact browser area and a consistent file count even when the source label matches', () => {
  const row = place('cache', 1e9, 'Chrome cache');
  const group: CareGroup = {
    ...editor().group,
    name: 'Chrome · Default',
    kind: 'privacy',
    safety: 'Rebuilds at a cost',
    reviewGroup: 'browser',
    area: 'cache|Chrome cache',
    bytes: 1e8,
    count: 1,
    ids: ['chrome'],
  };
  expect(describe(row, [group], 'windows').review).toEqual({ ids: group.ids, bytes: group.bytes });
  for (const change of [
    { reviewGroup: undefined },
    { area: undefined },
    { area: 'cache|Edge cache' },
    { area: 'packages|Chrome cache' },
    { bytes: row.logical + 1 },
    { ids: ['a', 'b'], count: 2 },
  ])
    expect(describe(row, [{ ...group, ...change }], 'windows').review).toBeUndefined();
});

it('distinguishes package sources and keeps the unknown remainder outside the hidden totals', async () => {
  const w = page(reading([place('packages', 2e9, 'npm cache'), place('packages', 3e9, 'pip cache'), place('history', 1e9)]));
  expect(w.get('.bars button.leave').text()).toContain('1 GB');
  expect(w.get('.places .last').text()).toContain('15 GB');
  const names = w.findAll('.places bdi').map((node) => node.text());
  expect(names).toContain('npm cache');
  expect(names).toContain('pip cache');
  await w.get('[data-testid=sc-hidden-action]').trigger('click');
  expect(w.emitted('navigate')).toEqual([['cleanup', 'extra']]);
  expect(call).not.toHaveBeenCalled();
  w.unmount();
});

it('shows small entries directly when the entire list fits in the smaller group', () => {
  const w = page(reading([place('mail', 2e8), place('photos', 1e8)]));
  expect(w.find('[data-testid=sc-smaller-places]').exists()).toBe(false);
  expect(w.findAll('.places button')).toHaveLength(3);
});

it('groups sub-500 MB places, filters by answer and shows a three-question panel without running actions', async () => {
  const w = page(reading([place('logs', 5e8), place('mail', 2e8), place('photos', 1e8), place('history', 4e9)]));
  expect(w.get('h3').text()).toBe('logs');
  expect(w.findAll('article dd')).toHaveLength(3);
  expect(w.get('[data-testid=sc-smaller-places]').text()).toContain('300 MB');
  expect(w.findAll('.places button').at(-1)?.text()).toContain('Not identified');
  await w.get('[data-testid=sc-smaller-places]').trigger('click');
  expect(w.findAll('.places button')).toHaveLength(5);
  await w.get('.bars button.app').trigger('click');
  expect(w.find('.places .last').exists()).toBe(false);
  expect(w.get('h3').text()).toBe('mail');
  expect(call).not.toHaveBeenCalled();
  w.unmount();
});

it('offers permissions only above 10% missing on a completed Mac check and opens Privacy without probing protected folders', async () => {
  const review = vi.fn();
  const global = { provide: { [reviewAccess]: review } };
  const w = mount(HiddenSpace, { props: pageProps(reading([], 10e9), 'unknown'), global });
  const action = () => w.get('[data-testid=sc-hidden-action]');
  expect(action().text()).not.toBe('Review permissions');
  const missing = reading([], 10e9 + 1);
  missing.space!.reasons = ['Protected app data'];
  await w.setProps({ drive: missing, loading: true });
  expect(action().text()).not.toBe('Review permissions');
  await w.setProps({ loading: false });
  expect(action().text()).toBe('Review permissions');
  expect(w.text()).toContain('Protected app data');
  await action().trigger('click');
  expect(review).toHaveBeenCalledExactlyOnceWith('protected');
  expect(w.emitted('navigate')).toBeUndefined();
  settings.careFolderChoice = false;
  await flushPromises();
  expect(action().text()).not.toBe('Review permissions');
  w.unmount();
  settings.careFolderChoice = true;
  const linux = mount(HiddenSpace, { props: pageProps(missing, 'unknown', 'linux'), global });
  expect(linux.get('[data-testid=sc-hidden-action]').text()).not.toBe('Review permissions');
  linux.unmount();
  expect(call).not.toHaveBeenCalled();
});

it('uses only a kind identifier on a user-initiated reveal, never a path or a cleanup command', async () => {
  const w = page(reading([{ ...place('backups'), folder: 'Library/Application Support/MobileSync/Backup' }]));
  expect(call).not.toHaveBeenCalled();
  await w.get('[data-testid=sc-hidden-action]').trigger('click');
  await flushPromises();
  expect(call).toHaveBeenCalledExactlyOnceWith('careHiddenFolder', { kind: 'backups' });
  w.unmount();
});
