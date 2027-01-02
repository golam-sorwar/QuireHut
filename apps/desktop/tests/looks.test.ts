import { describe, expect, it } from 'vitest';
import { builtInLooks, mixAdjust, previewFilter } from '@/lib/looks';
import { neutral } from '@/lib/studio';

describe('photo looks', () => {
  it('has the twelve built-in looks', () => {
    expect(builtInLooks.map((l) => l.name)).toEqual([
      'Natural',
      'Bright',
      'Warm',
      'Cool',
      'Soft',
      'Rich',
      'Faded',
      'Film',
      'Evening',
      'Black and white',
      'Strong black and white',
      'Sepia',
    ]);
  });

  it('strength 0 changes nothing', () => {
    const base = {
      ...neutral,
      exposure: 0.7,
      contrast: 22,
      curve: [
        { x: 0, y: 0.1 },
        { x: 1, y: 0.9 },
      ],
      curveBlue: [
        { x: 0, y: 0.05 },
        { x: 1, y: 0.95 },
      ],
    };
    for (const look of builtInLooks) {
      const mixed = mixAdjust(base, look.adjust, 0);
      expect(mixed).toEqual(base);
      expect(mixed).not.toBe(base);
      expect(mixed.curve).not.toBe(base.curve);
    }
  });

  it('mixes strength and gives instant preview filters', () => {
    const base = { ...neutral, curve: [], curveRed: [], curveGreen: [], curveBlue: [] };
    const warm = builtInLooks.find((l) => l.id === 'warm')!;
    const half = mixAdjust(base, warm.adjust, 50);
    expect(half.temperature).toBeCloseTo(warm.adjust.temperature / 2, 5);
    expect(half.contrast).toBeCloseTo(warm.adjust.contrast / 2, 5);
    const full = mixAdjust(base, warm.adjust, 100);
    expect(full.temperature).toBe(warm.adjust.temperature);

    const filter = previewFilter(warm.adjust);
    expect(typeof filter).toBe('string');
    expect(filter).toContain('brightness(');
    expect(filter).toContain('saturate(');
  });
});
