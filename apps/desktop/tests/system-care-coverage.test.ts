import { describe, it, expect } from 'vitest';
import { spaceLevel, browserCheck, waitingCaches } from '@/lib/system-care/coverage';
import { busyTools } from '@/lib/system-care/cleanup/impact';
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
  expect(lines[0]).toContain('Close npm and other programs that use Node and check again');
  expect(lines[1]).toContain('Close Yarn');
  const item = { id: 'a', name: 'x', source: 'Cargo downloads', bytes: 1 } as never;
  expect(busyTools([item], [{ id: 'a', status: 'in-use' }])).toContain('Close Cargo, then try again');
  expect(busyTools([item], [{ id: 'a', status: 'moved' }])).toBe('');
});
