import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { CareFolder } from '@/bindings/CareFolder';
import type { CareHiddenPlace } from '@/bindings/CareHiddenPlace';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import type { CareGroup } from '@/lib/system-care/sharedPlan';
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
  };
  return { row, group };
}

it('matches only separately verified compiled scripts, down to the source, count and logical bytes', () => {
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
      group: group.key,
      button: 'Add to Clean up',
    });
    expect(describe(row, [{ ...group, selected: true, picked: 2 }], 'windows').button).toBe('Review selection');
    expect(group.selected).toBe(false);
    const mismatches: Partial<CareGroup>[] = [
      { kind: 'leftovers' },
      { safety: 'Protected' },
      { safety: 'Rebuilds at a cost' },
      { name: 'Other editor' },
      { bytes: row.allocated },
      { count: 1 },
      { ids: [] },
      { ids: ['one', 'one'] },
      { ids: ['', 'other'] },
      { key: '' },
    ];
    for (const groups of [[], [group, group], ...mismatches.map((change) => [{ ...group, ...change }])]) {
      expect(describe(row, groups, 'macos')).toMatchObject({ answer: 'app', action: 'apps', group: undefined });
    }
    for (const change of [
      { files: 0 },
      { allocated: 0 },
      { allocated: Infinity },
      { category: 'Phone backups' },
      { name: 'Something else' },
    ]) {
      expect(describe({ ...row, ...change }, [group], 'macos').group).toBeUndefined();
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
      expect(row.group, kind).toBeUndefined();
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

function page(drive: CareFolder, initial = '', platform = 'macos', loading = false) {
  const context: SystemCareContext = {
    tabId: 'hidden',
    visible: true,
    revision: 1,
    folder: null,
    busy: false,
    error: '',
    snapshot: { platform } as SystemCareSnapshot,
  };
  return mount(HiddenSpace, { props: { drive, initial, context, loading, remaining: 0 } });
}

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
  const w = page(reading([], 10e9), 'unknown');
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
  expect(w.emitted('navigate')).toEqual([['privacy', 'permissions']]);
  settings.careFolderChoice = false;
  await flushPromises();
  expect(action().text()).not.toBe('Review permissions');
  w.unmount();
  settings.careFolderChoice = true;
  const linux = page(missing, 'unknown', 'linux');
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
