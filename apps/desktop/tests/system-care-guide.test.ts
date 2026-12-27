import { describe, expect, it } from 'vitest';
import type { SystemCareSnapshot } from '@/bindings/SystemCareSnapshot';
import { goals, destinations, recommend, recommendedGoal } from '@/lib/system-care/guide';
const now = 1700000000000;
const reading: SystemCareSnapshot = {
  observedAt: now,
  platform: 'linux',
  version: '1',
  scratchFree: 1024,
  scratchMissing: false,
  temporaryBytes: null,
  recoveryCount: null,
  captureCount: null,
  unsavedCount: 0,
  activeCount: 0,
  draftCount: 0,
  reservedMemoryMiB: 0,
  encoderSlots: 0,
  keepRecents: false,
  keepUnsaved: true,
  mailAutoStart: null,
  onBattery: null,
  freeMemoryMiB: null,
  cores: 4,
  folder: null,
};
describe('Guided review', () => {
  it('routes every concern to two distinct review screens', () => {
    for (const { id } of goals) {
      const result = recommend(id, null, now);
      expect(destinations[result.primary]).toBeDefined();
      expect(destinations[result.other]).toBeDefined();
      expect(result.primary).not.toBe(result.other);
    }
  });
  it('prioritises unsaved work and declines to infer safety from a stale or future reading', () => {
    const pending = { ...reading, draftCount: 1 };
    expect(recommendedGoal(pending, now)).toBe('export');
    expect(recommend('space', pending, now).primary).toBe('protected');
    for (const when of [now - 1, now + 300000]) {
      expect(recommendedGoal(pending, when)).toBe('space');
      expect(recommend('space', pending, when).primary).toBe('files');
    }
  });
  it('distinguishes actual work, an unavailable drive, hardware pressure and a user-selected symptom', () => {
    expect(recommend('slow', { ...reading, activeCount: 1 }, now).primary).toBe('activity');
    expect(recommend('slow', { ...reading, freeMemoryMiB: 128 }, now).other).toBe('preview');
    expect(recommend('export', { ...reading, scratchMissing: true }, now).primary).toBe('capacity');
    expect(recommend('launch', { ...reading, activeCount: 1 }, now).primary).toBe('startup');
  });
});
