import { describe, expect, it } from 'vitest';
import { adjusted, fresh, operations, type Part } from '@/lib/studio';

const part = (over: Partial<Part> = {}): Part => ({
  id: 'p1',
  name: 'Part',
  hidden: false,
  adjust: { ...fresh('jpeg', false).adjust, exposure: 0.4 },
  mask: { kind: 'subject', soft: 20, strokes: [], invert: false },
  ...over,
});

describe('image studio parts', () => {
  it('adds visible parts as adjust-part operations after crop and turn', () => {
    const s = fresh('jpeg', false);
    s.turn = 90;
    s.crop = { x: 1, y: 2, w: 100, h: 80 };
    s.parts = [part(), part({ id: 'p2', name: 'Hidden', hidden: true, mask: { kind: 'linear' } })];
    const ops = operations(s);
    const names = ops.map((o) => o.op);
    expect(names.indexOf('rotate')).toBeLessThan(names.indexOf('crop'));
    expect(names.indexOf('crop')).toBeLessThan(names.indexOf('adjust-part'));
    expect(ops.filter((o) => o.op === 'adjust-part')).toEqual([
      {
        op: 'adjust-part',
        adjust: expect.objectContaining({ exposure: 0.4 }),
        mask: expect.objectContaining({ kind: 'subject' }),
      },
    ]);
  });

  it('keeps parts out of the plan when there are none', () => {
    const s = fresh('jpeg', false);
    expect(adjusted(s).some((o) => o.op === 'adjust-part')).toBe(false);
  });
});
