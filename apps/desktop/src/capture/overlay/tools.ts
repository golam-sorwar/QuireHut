/** Writing a colour the way a person wants to paste it. */
import { pixelHex } from './controls';

export type ColourFormat = 'hex' | 'rgb' | 'hsl';

function clampByte(value: number): number {
  return Math.min(Math.max(Math.round(Number.isFinite(value) ? value : 0), 0), 255);
}

interface HslColour {
  h: number;
  s: number;
  l: number;
}

/** Converts RGB channel values (0..255) to rounded integer HSL (`h` 0..359, `s`/`l` 0..100). */
export function rgbToHsl(r: number, g: number, b: number): HslColour {
  const rn = clampByte(r) / 255;
  const gn = clampByte(g) / 255;
  const bn = clampByte(b) / 255;

  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const delta = max - min;
  const light = (max + min) / 2;

  if (delta === 0) {
    return { h: 0, s: 0, l: Math.round(light * 100) };
  }

  const sat = light > 0.5 ? delta / (2 - max - min) : delta / (max + min);

  let hue = 0;
  if (max === rn) {
    hue = ((gn - bn) / delta + (gn < bn ? 6 : 0)) * 60;
  } else if (max === gn) {
    hue = ((bn - rn) / delta + 2) * 60;
  } else {
    hue = ((rn - gn) / delta + 4) * 60;
  }

  const roundedHue = Math.round(hue) % 360;
  return {
    h: roundedHue,
    s: Math.round(sat * 100),
    l: Math.round(light * 100),
  };
}

/** Formats an RGB tuple as `#RRGGBB`, `rgb(r, g, b)` or `hsl(h, s%, l%)`. */
export function formatColour(rgb: readonly [number, number, number], format: ColourFormat): string {
  const r = clampByte(rgb[0]);
  const g = clampByte(rgb[1]);
  const b = clampByte(rgb[2]);
  if (format === 'rgb') return `rgb(${r}, ${g}, ${b})`;
  if (format === 'hsl') {
    const hsl = rgbToHsl(r, g, b);
    return `hsl(${hsl.h}, ${hsl.s}%, ${hsl.l}%)`;
  }
  return pixelHex(r, g, b);
}
