import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import CleanupPanel from '@/components/system-care/cleanup/CleanupPanel.vue';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import { reviewSelection, reviewTemporaryWork, type TemporaryItem } from '@/lib/system-care/cleanup/model';

const snapshot: SystemCareSnapshot = {
  observedAt: 1234,
  platform: 'linux',
  version: '1',
  scratchFree: null,
  scratchMissing: false,
  temporaryBytes: 12000,
  recoveryCount: 2,
  captureCount: 1,
  unsavedCount: 0,
  activeCount: 0,
  draftCount: 0,
  reservedMemoryMiB: 0,
  encoderSlots: 0,
  keepRecents: true,
  keepUnsaved: true,
  mailAutoStart: null,
  onBattery: null,
  freeMemoryMiB: null,
  cores: 4,
  folder: null,
};
const context: SystemCareContext = {
  tabId: 'tab',
  revision: 1,
  visible: true,
  busy: false,
  error: '',
  snapshot,
  folder: null,
};

describe('temporary workspace review', () => {
  it('distinguishes no temporary data from missing observations', () => {
    const empty = reviewTemporaryWork({ ...snapshot, temporaryBytes: 0 });
    expect(empty.workspace).toBe(0);
    expect(empty.partial).toBe(false);
    const partial = reviewTemporaryWork({ ...snapshot, temporaryBytes: null, captureCount: null });
    expect(partial.partial).toBe(true);
    expect(partial.workspace).toBeNull();
    expect(partial.counts.some((item) => item.value === null)).toBe(true);
  });

  it('offers only a read-only refresh and section links, never presenting usage as a saving', async () => {
    const panel = mount(CleanupPanel, { props: { context } });
    expect(panel.text()).not.toContain('12 KB');
    await panel.get('[data-testid=sc-task-protected]').trigger('click');
    expect(panel.text()).toContain('12 KB');
    expect(panel.text()).toContain('None verified');
    expect(panel.text()).toContain('Reclaimable space unknown');
    const review = panel.get('[data-testid="sc-cleanup-review"]');
    await review.trigger('click');
    await panel.get('section button').trigger('click');
    expect(panel.emitted('request')).toEqual([[{ type: 'refresh' }], [{ type: 'navigate', section: 'storage' }]]);
    await panel.setProps({ context: { ...context, busy: true, snapshot: null } });
    expect(review.attributes('disabled')).toBeDefined();
    expect(panel.text()).not.toContain('12 KB');
    await panel.setProps({ context: { ...context, snapshot: { ...snapshot, recoveryCount: null } } });
    expect(panel.text()).toContain('Partial review');
    await panel.setProps({ context: { ...context, snapshot: { ...snapshot, draftCount: 2 } } });
    expect(panel.text()).toContain('Save pending results');
    panel.unmount();
  });
});

function render(object = 'F1'): TemporaryItem {
  const identity = { session: 'S', object, parent: 'P' };
  return {
    current: identity,
    receipt: { ...identity },
    scope: 'scratch',
    finished: true,
    verifiedResult: true,
    dependencies: [],
    sourceSets: [['original']],
    rebuild: { bytes: 2 * 1024 ** 3, start: 5, end: 9 },
  };
}

describe('per-object checks when ownership evidence is available', () => {
  it('counts a verified derivative once and protects a different capture with the same label', () => {
    const item = Object.freeze({ ...render(), label: 'result' });
    const capture = { ...render('F2'), label: 'result', dependencies: ['capture'] as const };
    const input = Object.freeze([item, item, capture]);
    const original = JSON.stringify(input);
    const { storage, results } = reviewSelection(input, 'S');
    expect([...storage]).toEqual([['F1', item.rebuild]]);
    expect(results[2]).toMatchObject({ status: 'still-needed', dependencies: ['capture'] });
    expect(JSON.stringify(input)).toBe(original);
  });

  it.each([
    [{ receipt: null }, 'ownership-unknown'],
    [{ receipt: { ...render().current, parent: 'old' } }, 'identity-changed'],
    [{ receipt: { ...render().current, session: 'old' } }, 'identity-changed'],
    [{ receipt: { ...render().current, object: 'another' } }, 'identity-changed'],
    [{ scope: 'redirected' }, 'outside-scope'],
    [{ scope: 'outside' }, 'outside-scope'],
    [{ dependencies: null }, 'dependencies-unknown'],
    [{ sourceSets: [] }, 'original-unavailable'],
    [{ finished: false }, 'result-unverified'],
    [{ verifiedResult: false }, 'result-unverified'],
  ] as const)('rejects uncertain or ineligible evidence %o', (change, status) => {
    const { storage, results } = reviewSelection([{ ...render(), ...change }], 'S');
    expect(results[0]?.status).toBe(status);
    expect(storage.size).toBe(0);
  });

  it.each(['preview', 'print', 'recovery', 'draft', 'sync', 'offline', 'partial', 'capture'] as const)(
    'blocks every reference to an object needed by %s',
    (dependency) => {
      const { storage, results } = reviewSelection([render(), { ...render(), dependencies: [dependency] }], 'S');
      expect(storage.size).toBe(0);
      expect(results[0]?.status).toBe('conflicting-evidence');
    },
  );

  it('requires at least one complete source set to survive the combined selection', () => {
    const item = { ...render(), sourceSets: [['A', 'B'], ['C']] };
    expect(reviewSelection([item, render('A')], 'S').storage.has('F1')).toBe(true);
    const { results, storage } = reviewSelection([item, render('A'), render('C')], 'S');
    expect(results[0]?.status).toBe('last-source-selected');
    expect(storage.has('F1')).toBe(false);
  });
});
