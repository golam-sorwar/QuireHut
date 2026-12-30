import { expect, it } from 'vitest';
import { formatColour } from '@/capture/overlay/tools';

it('writes a colour as hex, rgb and hsl, and keeps wrong values inside their range', () => {
  const cases: [[number, number, number], string, string, string][] = [
    [[0, 0, 0], '#000000', 'rgb(0, 0, 0)', 'hsl(0, 0%, 0%)'],
    [[255, 0, 0], '#FF0000', 'rgb(255, 0, 0)', 'hsl(0, 100%, 50%)'],
    [[0, 0, 255], '#0000FF', 'rgb(0, 0, 255)', 'hsl(240, 100%, 50%)'],
    [[128, 128, 128], '#808080', 'rgb(128, 128, 128)', 'hsl(0, 0%, 50%)'],
    [[-10, 300, Number.NaN], '#00FF00', 'rgb(0, 255, 0)', 'hsl(120, 100%, 50%)'],
  ];
  for (const [rgb, hex, asRgb, asHsl] of cases)
    expect([formatColour(rgb, 'hex'), formatColour(rgb, 'rgb'), formatColour(rgb, 'hsl')]).toEqual([hex, asRgb, asHsl]);
});
