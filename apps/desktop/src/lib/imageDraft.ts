/** The edits of a picture as text that can be kept, and back. It holds settings and never pixels. */
import type { ImageInfo } from '@/bindings/ImageInfo';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { flag, list, maybe, number, one, record, shape, text, whole } from './recovery';
import { fresh, neutral, type Studio } from './studio';

const part = number(-10, 10),
  spot = shape({ x: part, y: part }),
  area = shape({ x: number(0), y: number(0), w: number(1), h: number(1) }),
  colour = (v: unknown) => typeof v === 'string' && /^#[0-9a-f]{6}([0-9a-f]{2})?$/i.test(v),
  level = number(-1000, 1000),
  curve = list(spot, 1000),
  stroke = shape({ keep: flag, width: number(0, 1), points: list(spot, 200_000, 1) }),
  colourRange = shape({
    colour: one('red', 'orange', 'yellow', 'green', 'aqua', 'blue', 'purple', 'magenta'),
    hue: level,
    saturation: level,
    brightness: level,
  }),
  adjust = shape({
    exposure: level,
    brightness: level,
    contrast: level,
    saturation: level,
    vibrance: level,
    temperature: level,
    tint: level,
    black: level,
    white: level,
    gamma: level,
    grayscale: flag,
    blur: level,
    sharpen: level,
    denoise: level,
    curve,
    curveRed: curve,
    curveGreen: curve,
    curveBlue: curve,
    highlights: level,
    shadows: level,
    whites: level,
    blacks: level,
    clarity: level,
    vignette: level,
    fade: level,
    grain: level,
    colours: list(colourRange, 8),
  }),
  partMask = shape({
    kind: one('subject', 'background', 'brush', 'linear', 'radial', 'luminance'),
    invert: maybe(flag),
    soft: maybe(level),
    strokes: maybe(list(stroke, 200_000)),
    from: maybe(spot),
    to: maybe(spot),
    centre: maybe(spot),
    radius: maybe(number(0, 10)),
    low: maybe(number(0, 1)),
    high: maybe(number(0, 1)),
  }),
  // Pictures are named by their number among the further files.
  picture = whole(0, 7);
const valid = shape({
  page: whole(0, 100_000),
  cutout: maybe(
    shape({
      strokes: list(stroke, 200_000),
      edge: shape({ soft: level, grow: level, fine: flag, clean: flag }),
      wall: maybe(shape({ colour: maybe(colour), reach: level, spill: level })),
      fill: one('clear', 'colour', 'gradient', 'blur', 'picture'),
      colour,
      second: colour,
      angle: level,
      blur: level,
      picture: maybe(picture),
    }),
  ),
  logo: maybe(shape({ file: picture, x: part, y: part, width: part, opacity: part, angle: level, tile: flag })),
  turn: (v) => [0, 90, 180, 270].includes(v as number),
  straighten: number(-180, 180),
  flipH: flag,
  flipV: flag,
  sheet: maybe(list(spot, 4, 4)),
  look: one('keep', 'colour', 'grey', 'black-white'),
  crop: maybe(area),
  adjust,
  hide: shape({ areas: list(area, 10_000), mode: one('opaque', 'blur', 'pixelate') }),
  labels: list(
    shape({ text: text(), x: part, y: part, size: part, colour, opacity: part, angle: level, tile: flag, bold: flag }),
    10_000,
  ),
  shapes: list(
    shape({
      kind: one('rectangle', 'ellipse', 'line', 'arrow', 'polyline'),
      points: list(spot, 200_000, 2),
      colour,
      width: part,
      fill: maybe(colour),
      opacity: part,
    }),
    10_000,
  ),
  parts: list(
    shape({
      id: text(),
      name: text(),
      hidden: flag,
      adjust,
      mask: partMask,
    }),
    100,
  ),
  size: maybe(shape({ w: whole(1, 65_000), h: whole(1, 65_000) })),
  locked: flag,
  mode: one('fit', 'cover', 'pad', 'stretch'),
  anchor: one('centre', 'top-left', 'top', 'top-right', 'left', 'right', 'bottom-left', 'bottom', 'bottom-right'),
  upscale: flag,
  ppi: maybe(number(0, 1e6)),
  background: colour,
  format: one('jpeg', 'png', 'webp', 'avif', 'tiff', 'bmp', 'gif', 'ico'),
  quality: number(0, 100),
  lossless: flag,
  limit: maybe(number(0, 1e15)),
  policy: one('preserve', 'remove-personal', 'strip', 'keep-date'),
});

/** The settings and the files they use. Nothing when they could not be read back. */
export function packPicture(s: Studio): { data: string; extras: string[] } | null {
  const extras: string[] = [];
  const named = (f: OpenedFile) => extras.push(f.handle) - 1;
  const all = {
    ...s,
    cutout: s.cutout && { ...s.cutout, picture: s.cutout.picture && named(s.cutout.picture) },
    logo: s.logo && { ...s.logo, file: named(s.logo.file) },
  };
  const data = JSON.stringify(all);
  return valid(JSON.parse(data)) ? { data, extras } : null;
}
/** The settings again, or nothing when any part of them is not what this version writes. */
export function unpackPicture(data: string, extras: OpenedFile[], info: ImageInfo): Studio | null {
  let raw: unknown;
  try {
    raw = JSON.parse(data);
  } catch {
    return null;
  }
  if (!record(raw)) return null;
  // A setting that came later has the value it starts with.
  if (raw.adjust !== undefined && !record(raw.adjust)) return null;
  if (raw.parts !== undefined && !Array.isArray(raw.parts)) return null;
  const rawParts = Array.isArray(raw.parts)
    ? raw.parts.map((p) => (record(p) && record(p.adjust) ? { ...p, adjust: { ...neutral, ...p.adjust } } : p))
    : [];
  const s = {
    ...fresh(info.format, info.alpha),
    ...raw,
    adjust: { ...neutral, ...(raw.adjust as Record<string, unknown> | undefined) },
    parts: rawParts,
  };
  if (!valid(s) || s.page >= Math.max(1, info.pageSizes.length)) return null;
  const file = (n: unknown) => {
    const f = extras[n as number];
    return f?.info?.type === 'image' ? f : null;
  };
  if (s.logo) {
    const f = file(s.logo.file);
    if (!f) return null;
    s.logo = { ...s.logo, file: f };
  }
  if (s.cutout && s.cutout.picture !== null) {
    const f = file(s.cutout.picture);
    if (!f) return null;
    s.cutout = { ...s.cutout, picture: f };
  }
  return s;
}
