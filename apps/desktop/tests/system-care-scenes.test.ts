import { describe, it, expect } from 'vitest';
import { askCare, hero, speed } from '@/lib/system-care/scenes';
import { findings, verdict, type Observations } from '@/lib/system-care/check';

function reading(scratchFree: number | null): Observations {
  const clean = { plan: 'empty', limited: false, skipped: 0, items: [], sources: [] };
  return {
    cleanup: clean,
    privacy: clean,
    recovery: { unavailable: 0, released: 0, batches: [] },
    apps: {
      observedAt: 1,
      sources: [
        { kind: 'app', label: 'Applications', account: false, state: 'checked', skipped: 0, entries: [] },
        {
          kind: 'startup',
          label: 'Login',
          account: true,
          state: 'checked',
          skipped: 0,
          entries: [{ name: 'Notes', version: null, modified: null, token: 'one' }],
        },
      ],
    },
    performance: {
      observedAt: 1,
      elapsedMs: 250,
      totalCpuPercent: 12,
      partial: false,
      entries: [{ name: 'Notes', instances: 1, memoryBytes: null, cpuPercent: 1 }],
    },
    storage: {
      scratchFree,
      scratchCapacity: 80_000_000_000,
      scratchMissing: scratchFree === null,
      cpuTicks: null,
      observedAt: 1,
      platform: 'test',
      unsavedCount: 0,
      activeCount: 0,
      draftCount: 0,
      reservedMemoryMiB: 0,
      encoderSlots: 0,
      onBattery: null,
      freeMemoryMiB: null,
      cores: 4,
      running: 0,
      taskLimit: 1,
      memoryLimitMiB: 1024,
      encoderLimit: 1,
    },
    maintenance: {
      settings: { enabled: false, intervalMinutes: 5, minimumGiB: 2, cpuPercent: 90, mainsOnly: false, quiet: false },
      revision: 1,
      running: false,
      error: false,
      lowSpace: false,
      highCpu: false,
      history: [],
    },
  };
}
describe('The room summaries', () => {
  it('says that the home drive is low when only that drive is', () => {
    const data = reading(10_000_000_000);
    data.maintenance!.homeLowSpace = true;
    const card = findings(data, [], false).find((c) => c.id === 'maintenance')!;
    expect([card.state, card.detail]).toEqual(['attention', 'Your home drive is low on space.']);
    expect(hero('maintenance', data, 0, null, null).title).toBe('Your home drive is low on space');
  });
  it('distinguishes a nearly full workspace with warnings off from an unknown one and a quiet one with login items', () => {
    const title = (free: number | null) => verdict(findings(reading(free), [], false)).title;
    expect(title(null)).toBe('Not fully checked');
    expect(title(10_000_000_000)).toBe('All good');
    expect(title(0)).toBe('Needs attention');
    expect(title(1)).toBe('Needs attention');
  });
  it('never gives the all-clear after even a small gap and still puts urgent findings first', () => {
    const data = reading(10_000_000_000);
    const summary = () => verdict(findings(data, [], false));
    data.performance!.memoryMissing = 1;
    expect(summary()).toMatchObject({ title: 'Not fully checked', partial: true });
    data.performance!.memoryMissing = 0;
    data.apps!.sources[0]!.skipped = 1;
    expect(summary().title).toBe('Not fully checked');
    data.apps!.sources[0]!.skipped = 0;
    data.privacy!.sources = [{ name: 'Browser', status: 'In use or locked', count: 0 }];
    expect(summary().title).toBe('Not fully checked');
    data.privacy!.sources = [];
    expect(verdict(findings(data, [], undefined)).title).toBe('Not fully checked');
    data.apps!.sources[0]!.state = 'unavailable';
    expect(summary().title).toBe('Not fully checked');
    data.apps!.sources[0]!.state = 'checked';
    data.privacy!.limited = true;
    expect(summary().title).toBe('Not fully checked');
    data.storage!.scratchFree = 0;
    expect(summary().title).toBe('Needs attention');
  });
  it('keeps unavailable facts out of the zero and comfortable states', () => {
    expect(speed({})).toBe('Unknown');
    expect(hero('cleanup', {}, 0, null, null).title).toContain('weren’t checked');
    expect(hero('cleanup', reading(2_000_000_000), 99_999_999, 0, 0).title).toContain('to review');
    expect(hero('cleanup', reading(2_000_000_000), 0, 0, 0).title).toBe('No eligible files in this check');
    expect(hero('safety', {}, 0, null, null).title).not.toContain('Nothing waiting');
    expect(hero('safety', {}, 0, null, null).subtitle).toContain('Downloads');
  });
  it('routes questions to a review without performing a change', () => {
    expect(askCare('Look behind the scenes')).toEqual(['apps', 'behind']);
    expect(askCare('Show permissions')).toEqual(['privacy', 'permissions']);
    expect(askCare('My laptop is full')).toEqual(['storage', undefined]);
    expect(askCare('UNDO my last move')).toEqual(['safety', undefined]);
    expect(askCare('Watch an installation')).toEqual(['apps', 'watch']);
    expect(askCare('What is using my file?')).toEqual(['performance', 'using']);
    expect(askCare('delete all my files')).toBeUndefined();
    expect(askCare('I cannot eject my USB drive')).toEqual(['performance', 'using']);
    expect(askCare('review my Python build cache')).toEqual(['cleanup', 'extra']);
    expect(askCare('clear my recent files')).toEqual(['privacy', 'recent']);
    expect(askCare('organize downloads')).toEqual(['storage', 'tidy']);
    expect(askCare('compare my archive')).toEqual(['storage', 'archive']);
  });
});
