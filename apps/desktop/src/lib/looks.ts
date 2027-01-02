import type { Adjust } from '@/bindings/Adjust';
import type { Point } from '@/bindings/Point';
import { neutral } from './studio';

export type PhotoLook = {
  id: string;
  name: string;
  adjust: Required<Adjust>;
};

const a = (v: Partial<Required<Adjust>>): Required<Adjust> => ({
  ...neutral,
  curve: [],
  curveRed: [],
  curveGreen: [],
  curveBlue: [],
  ...v,
});

const curve = (...pts: [number, number][]): Point[] => pts.map(([x, y]) => ({ x, y }));

export const builtInLooks: PhotoLook[] = [
  {
    id: 'natural',
    name: 'Natural',
    adjust: a({ contrast: 8, saturation: 6, vibrance: 8, whites: 6, blacks: -4, sharpen: 8 }),
  },
  {
    id: 'bright',
    name: 'Bright',
    adjust: a({ exposure: 0.35, contrast: 6, highlights: -10, shadows: 18, whites: 10, vibrance: 10, saturation: 4 }),
  },
  {
    id: 'warm',
    name: 'Warm',
    adjust: a({ temperature: 22, tint: 4, saturation: 6, vibrance: 10, contrast: 5, highlights: -6 }),
  },
  {
    id: 'cool',
    name: 'Cool',
    adjust: a({ temperature: -20, tint: -4, saturation: -4, vibrance: 6, contrast: 8, highlights: -4, whites: 4 }),
  },
  {
    id: 'soft',
    name: 'Soft',
    adjust: a({ contrast: -12, highlights: -10, shadows: 12, blacks: 10, fade: 8, clarity: -10, saturation: -6 }),
  },
  {
    id: 'rich',
    name: 'Rich',
    adjust: a({ contrast: 16, saturation: 14, vibrance: 18, whites: 8, blacks: -10, clarity: 12, sharpen: 6 }),
  },
  {
    id: 'faded',
    name: 'Faded',
    adjust: a({
      contrast: -10,
      saturation: -18,
      fade: 22,
      blacks: 18,
      highlights: -8,
      shadows: 6,
      curve: curve([0, 0.06], [0.25, 0.28], [0.5, 0.52], [0.75, 0.74], [1, 0.96]),
    }),
  },
  {
    id: 'film',
    name: 'Film',
    adjust: a({
      contrast: 12,
      saturation: -8,
      temperature: 6,
      fade: 10,
      grain: 12,
      highlights: -12,
      shadows: 8,
      blacks: -6,
      curve: curve([0, 0.04], [0.2, 0.18], [0.5, 0.52], [0.8, 0.82], [1, 0.98]),
      curveBlue: curve([0, 0.08], [0.5, 0.5], [1, 0.94]),
    }),
  },
  {
    id: 'evening',
    name: 'Evening',
    adjust: a({
      exposure: -0.2,
      contrast: 14,
      temperature: -10,
      tint: 6,
      saturation: -10,
      highlights: -18,
      shadows: -8,
      blacks: -10,
      vignette: 18,
    }),
  },
  {
    id: 'black-and-white',
    name: 'Black and white',
    adjust: a({ grayscale: true, contrast: 14, whites: 8, blacks: -10, clarity: 8, sharpen: 6 }),
  },
  {
    id: 'strong-black-and-white',
    name: 'Strong black and white',
    adjust: a({ grayscale: true, contrast: 34, whites: 14, blacks: -24, highlights: -10, shadows: 10, clarity: 18, sharpen: 10 }),
  },
  {
    id: 'sepia',
    name: 'Sepia',
    adjust: a({ grayscale: true, contrast: 8, temperature: 28, fade: 18, highlights: -6, shadows: 4, blacks: 6 }),
  },
];

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

function lerpPoint(a: Point, b: Point, t: number): Point {
  return { x: lerp(a.x, b.x, t), y: lerp(a.y, b.y, t) };
}

function sampleCurve(points: Point[], x: number): number {
  if (points.length === 0) return x;
  const sorted = [...points].sort((p, q) => p.x - q.x);
  const first = sorted[0]!;
  const last = sorted[sorted.length - 1]!;
  if (x <= first.x) return first.y;
  for (let i = 1; i < sorted.length; i++) {
    const p = sorted[i - 1]!;
    const q = sorted[i]!;
    if (x <= q.x) {
      const span = q.x - p.x || 1;
      return lerp(p.y, q.y, (x - p.x) / span);
    }
  }
  return last.y;
}

function mixCurve(base: Point[], look: Point[], t: number): Point[] {
  if (t <= 0) return base.map((p) => ({ ...p }));
  if (t >= 1) return look.map((p) => ({ ...p }));
  const a = base.length
    ? base
    : [
        { x: 0, y: 0 },
        { x: 1, y: 1 },
      ];
  const b = look.length
    ? look
    : [
        { x: 0, y: 0 },
        { x: 1, y: 1 },
      ];
  if (a.length === b.length) {
    return a.map((p, i) => lerpPoint(p, b[i] ?? p, t));
  }
  const count = Math.max(a.length, b.length);
  const xs = Array.from({ length: count }, (_, i) => i / (count - 1));
  return xs.map((x) => ({ x, y: lerp(sampleCurve(a, x), sampleCurve(b, x), t) }));
}

type ColourRange = Required<Adjust>['colours'][number];
const BANDS = ['red', 'orange', 'yellow', 'green', 'aqua', 'blue', 'purple', 'magenta'] as const;

function mixColours(base: ColourRange[], look: ColourRange[], t: number): ColourRange[] {
  const A = new Map(base.map((c) => [c.colour, c]));
  const B = new Map(look.map((c) => [c.colour, c]));
  const out: ColourRange[] = [];
  for (const colour of BANDS) {
    const a = A.get(colour);
    const b = B.get(colour);
    if (!a && !b) continue;
    const hue = lerp(a?.hue ?? 0, b?.hue ?? 0, t);
    const saturation = lerp(a?.saturation ?? 0, b?.saturation ?? 0, t);
    const brightness = lerp(a?.brightness ?? 0, b?.brightness ?? 0, t);
    if (Math.abs(hue) < 0.001 && Math.abs(saturation) < 0.001 && Math.abs(brightness) < 0.001) continue;
    out.push({ colour, hue, saturation, brightness });
  }
  return out;
}

export function mixAdjust(base: Required<Adjust>, look: Required<Adjust>, strength: number): Required<Adjust> {
  const t = Math.min(1, Math.max(0, strength / 100));
  const colours =
    t <= 0
      ? (base.colours ?? []).map((c) => ({ ...c }))
      : t >= 1
        ? (look.colours ?? []).map((c) => ({ ...c }))
        : mixColours(base.colours ?? [], look.colours ?? [], t);
  if (t === 0) {
    return {
      ...base,
      curve: base.curve.map((p) => ({ ...p })),
      curveRed: base.curveRed.map((p) => ({ ...p })),
      curveGreen: base.curveGreen.map((p) => ({ ...p })),
      curveBlue: base.curveBlue.map((p) => ({ ...p })),
      colours,
    };
  }
  if (t >= 1) {
    return {
      ...look,
      curve: look.curve.map((p) => ({ ...p })),
      curveRed: look.curveRed.map((p) => ({ ...p })),
      curveGreen: look.curveGreen.map((p) => ({ ...p })),
      curveBlue: look.curveBlue.map((p) => ({ ...p })),
      colours,
    };
  }
  return {
    exposure: lerp(base.exposure, look.exposure, t),
    brightness: lerp(base.brightness, look.brightness, t),
    contrast: lerp(base.contrast, look.contrast, t),
    saturation: lerp(base.saturation, look.saturation, t),
    vibrance: lerp(base.vibrance, look.vibrance, t),
    temperature: lerp(base.temperature, look.temperature, t),
    tint: lerp(base.tint, look.tint, t),
    black: lerp(base.black, look.black, t),
    white: lerp(base.white, look.white, t),
    highlights: lerp(base.highlights, look.highlights, t),
    shadows: lerp(base.shadows, look.shadows, t),
    whites: lerp(base.whites, look.whites, t),
    blacks: lerp(base.blacks, look.blacks, t),
    gamma: lerp(base.gamma, look.gamma, t),
    grayscale: t < 0.5 ? base.grayscale : look.grayscale,
    blur: lerp(base.blur, look.blur, t),
    sharpen: lerp(base.sharpen, look.sharpen, t),
    denoise: lerp(base.denoise, look.denoise, t),
    clarity: lerp(base.clarity, look.clarity, t),
    vignette: lerp(base.vignette, look.vignette, t),
    fade: lerp(base.fade, look.fade, t),
    grain: lerp(base.grain, look.grain, t),
    curve: mixCurve(base.curve, look.curve, t),
    curveRed: mixCurve(base.curveRed, look.curveRed, t),
    curveGreen: mixCurve(base.curveGreen, look.curveGreen, t),
    curveBlue: mixCurve(base.curveBlue, look.curveBlue, t),
    colours,
  };
}

export function previewFilter(a: Required<Adjust>): string {
  const exposure = 1 + a.exposure * 0.25;
  const brightness = 1 + a.brightness / 200 + a.whites / 300 + a.shadows / 400;
  const contrast = 1 + a.contrast / 140 + a.blacks / -500;
  const saturate = a.grayscale ? 0 : Math.max(0, 1 + a.saturation / 100 + a.vibrance / 160);
  const sepia = !a.grayscale && a.temperature > 15 && a.saturation < 0 ? Math.min(0.6, a.temperature / 120) : 0;
  const hue = a.temperature * 0.25 + a.tint * 0.15;
  const blur = a.blur > 0 ? a.blur / 30 : 0;
  const parts = [
    `brightness(${(exposure * brightness).toFixed(3)})`,
    `contrast(${contrast.toFixed(3)})`,
    `saturate(${saturate.toFixed(3)})`,
  ];
  if (Math.abs(hue) > 0.5) parts.push(`hue-rotate(${hue.toFixed(1)}deg)`);
  if (sepia > 0.01) parts.push(`sepia(${sepia.toFixed(3)})`);
  if (blur > 0.05) parts.push(`blur(${blur.toFixed(2)}px)`);
  return parts.join(' ');
}

export function sameAdjust(a: Required<Adjust>, b: Required<Adjust>): boolean {
  const keys: (keyof Required<Adjust>)[] = [
    'exposure',
    'brightness',
    'contrast',
    'saturation',
    'vibrance',
    'temperature',
    'tint',
    'black',
    'white',
    'highlights',
    'shadows',
    'whites',
    'blacks',
    'gamma',
    'grayscale',
    'blur',
    'sharpen',
    'denoise',
    'clarity',
    'vignette',
    'fade',
    'grain',
  ];
  if (keys.some((k) => a[k] !== b[k])) return false;
  const curves: (keyof Required<Adjust>)[] = ['curve', 'curveRed', 'curveGreen', 'curveBlue'];
  return curves.every((k) => {
    const aa = a[k] as Point[];
    const bb = b[k] as Point[];
    return (
      aa.length === bb.length &&
      aa.every((p, i) => {
        const q = bb[i];
        return !!q && p.x === q.x && p.y === q.y;
      })
    );
  });
}
