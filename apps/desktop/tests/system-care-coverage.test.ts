import { describe, it, expect } from 'vitest';
import { spaceLevel, browserCheck, places, waitingCaches } from '@/lib/system-care/coverage';
import { beforeMoving, busyTools } from '@/lib/system-care/cleanup/impact';
import { appCount, appLabel, hero } from '@/lib/system-care/scenes';
import type { CarePlan } from '@/bindings/CarePlan';
import type { AppLocation } from '@/bindings/AppLocation';

describe('Computer Care coverage', () => {
  it('warns below a tenth up to 15 GB and treats less than 5 GB as urgent', () => {
    const gb = 1e9;
    expect(spaceLevel(null, 64 * gb)).toBe('unknown');
    expect(spaceLevel(0, 64 * gb)).toBe('full');
    expect(spaceLevel(4 * gb, 32 * gb)).toBe('urgent');
    expect(spaceLevel(6 * gb, 64 * gb)).toBe('low');
    expect(spaceLevel(7 * gb, 64 * gb)).toBe('normal');
    expect(spaceLevel(14 * gb, 1024 * gb)).toBe('low');
    expect(spaceLevel(15 * gb, 1024 * gb)).toBe('normal');
  });
  it('counts checked browsers once and never sums recent or locked bytes into movable files', () => {
    const source = { name: 'Chrome · Default', status: 'Checked', count: 0 };
    const plan: CarePlan = {
      plan: 'test',
      items: [],
      skipped: 0,
      limited: false,
      sources: [source, { ...source, name: 'Chrome · Profile 1' }],
    };
    expect(browserCheck(plan)).toBe('1 browser checked');
    plan.sources.push({ name: 'Edge · Default', status: 'In use or locked', count: 0, waiting: { recent: 15, locked: 400 } });
    expect(browserCheck(plan)).toBe('At least 1 browser checked');
    expect(waitingCaches(plan).join(' ')).toContain('400 B locked');
    expect(waitingCaches(plan).join(' ')).toContain('15 B too recent');
    expect(browserCheck(null)).toBe('Not checked');
  });
  it('counts each app once, separates built-ins and reports incomplete locations', () => {
    const app = { name: 'Photo', version: null, modified: null, token: 'one', identity: 'group' };
    const place: AppLocation = {
      kind: 'app',
      account: true,
      label: 'Applications',
      state: 'checked',
      skipped: 1,
      entries: [app, { ...app, token: 'two' }, { ...app, identity: 'other', token: 'system', category: 'system' }],
    };
    const data = { apps: { observedAt: 1, sources: [place] } };
    expect(appLabel(data)).toBe('At least 1 app');
    expect(appCount(data, 'app')).toBe(1);
    expect(hero('apps', data, 0, null, null).subtitle).toContain('1 built-in app');
    place.entries = [];
    expect(appLabel(data)).toBe('Not fully checked');
  });
});

it('names the package tool to close', () => {
  const source = (name: string, locked?: number) => ({
    name,
    count: 0,
    status: 'In use or locked',
    ...(locked ? { waiting: { locked, recent: 0 } } : {}),
  });
  const plan = {
    plan: '',
    items: [],
    skipped: 0,
    limited: false,
    sources: [source('npm downloads', 5e6), source('Yarn downloads')],
  };
  const lines = waitingCaches(plan as never);
  expect(lines[0]).toContain('Close npm, pnpm and Yarn and check again');
  expect(lines[1]).toContain('Close npm, pnpm and Yarn');
  const item = { id: 'a', name: 'x', source: 'Cargo downloads', bytes: 1 } as never;
  expect(busyTools([item], [{ id: 'a', status: 'in-use' }])).toContain('Close Cargo, then try again');
  expect(busyTools([item], [{ id: 'a', status: 'moved' }])).toBe('');
});

it('keeps empty, unavailable, in-use, protected and partly checked places apart', () => {
  const source = (name: string, status: string, more = {}) => ({ name, status, count: 0, ...more });
  const plan = {
    plan: '',
    items: [],
    skipped: 0,
    limited: false,
    sources: [
      source('Firefox · profile 1', 'In use or locked'),
      source('Go build cache', 'Checked'),
      source('npm downloads', 'Missing or unavailable'),
      source('Old installers', 'Permission needed'),
      source('Project builds', 'Partial', {
        excluded: [
          { name: 'site / node_modules', reason: 'private', bytes: 5e6 },
          { name: 'engine / target', reason: 'large', bytes: 9e9 },
        ],
      }),
    ],
  };
  const found = new Map(places(plan).map(({ state, rows }) => [state, rows]));
  expect([...found.keys()]).toEqual(['in-use', 'protected', 'access', 'partial', 'unavailable', 'empty']);
  expect(found.get('in-use')![0]!.words).toContain('Close Firefox and check again');
  expect(found.get('protected')).toEqual([
    { state: 'protected', name: 'site / node_modules', words: expect.stringContaining('key'), bytes: '5 MB' },
  ]);
  expect(found.get('partial')![0]).toMatchObject({ name: 'engine / target', bytes: 'At least 9 GB' });
  expect(found.get('empty')![0]!.name).toBe('Go build cache');
});

it('says before a move what frees itself, what needs the Trash and what does not come back', () => {
  const item = (source: string, releases?: boolean) =>
    ({ id: source, name: 'x', source, bytes: 1e6, keeper: null, modified: 1, releases }) as never;
  const rows = [
    { kind: 'cleanup' as const, item: item('Go build cache', true) },
    { kind: 'folders' as const, item: item('Old installers') },
  ];
  const words = (days?: number) => Object.fromEntries(beforeMoving(rows, days, 'Trash').map((f) => [f.id, f.words]));
  expect(words().space).not.toContain('for good');
  expect(words(7).space).toContain('QuireHut deletes 1 MB for good after 7 days');
  expect(words().trash).toContain('Old installers');
  expect(words().trash).not.toContain('Go build cache');
  expect(words().again).toBe('Go build cache');
  expect(words().never).toContain('Old installers');
});
