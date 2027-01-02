/** The edits of a picture as text that can be kept, and back. It holds settings and never pixels. */
import type { ImageInfo } from '@/bindings/ImageInfo';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { type Check, flag, list, maybe, number, one, record, shape, text, whole } from './recovery';
import { fresh, neutral, type Studio } from './studio';

const part = number(-10, 10),
  spot = shape({ x: part, y: part }),
  area = shape({ x: number(0), y: number(0), w: number(1), h: number(1) }),
  colour = (v: unknown) => typeof v === 'string' && /^#[0-9a-f]{6}([0-9a-f]{2})?$/i.test(v),
  level = number(-1000, 1000),
  curve = list(spot, 1000),
  // Pictures are named by their number among the further files.
  picture = whole(0, 7);
const layer = shape({ id: whole(1, 1e9), order: whole(0, 100_000), locked: flag, hidden: flag, group: whole(0, 1e9) });
const placed = (checks: Record<string, Check>): Check => {
  const prior = shape(checks),
    current = shape({ ...checks, layer });
  return (v) => prior(v) || current(v);
};
const photo = placed({ file: picture, x: part, y: part, width: part, opacity: part, angle: level, tile: flag });
const valid = shape({
  page: whole(0, 100_000),
  cutout: maybe(
    shape({
      strokes: list(shape({ keep: flag, width: number(0, 1), points: list(spot, 200_000, 1) }), 200_000),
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
  logo: maybe(photo),
  pictures: list(photo, 6),
  turn: (v) => [0, 90, 180, 270].includes(v as number),
  straighten: number(-180, 180),
  flipH: flag,
  flipV: flag,
  sheet: maybe(list(spot, 4, 4)),
  look: one('keep', 'colour', 'grey', 'black-white'),
  crop: maybe(area),
  adjust: shape({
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
  }),
  hide: shape({ areas: list(area, 10_000), mode: one('opaque', 'blur', 'pixelate') }),
  labels: list(
    placed({ text: text(), x: part, y: part, size: part, colour, opacity: part, angle: level, tile: flag, bold: flag }),
    10_000,
  ),
  shapes: list(
    placed({
      kind: one('rectangle', 'ellipse', 'line', 'arrow', 'polyline'),
      points: list(spot, 200_000, 2),
      colour,
      width: part,
      fill: maybe(colour),
      opacity: part,
    }),
    10_000,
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
    pictures: s.pictures.map((p) => ({ ...p, file: named(p.file) })),
    logo: s.logo && { ...s.logo, file: named(s.logo.file) },
  };
  const data = JSON.stringify(all);
  return valid(JSON.parse(data)) ? { data, extras } : null;
}
/** The settings again, or nothing when any part of them is not what this version writes. */
export function unpackPicture(
  data: string,
  extras: OpenedFile[],
  info: ImageInfo,
  kind: 'recovery' | 'project' = 'recovery',
): Studio | null {
  let raw: unknown;
  try {
    raw = JSON.parse(data);
  } catch {
    return null;
  }
  if (!record(raw) || (kind === 'project' && !valid(raw))) return null;
  // A setting that came later has the value it starts with.
  const s = { ...fresh(info.format, info.alpha), ...raw, adjust: { ...neutral, ...(raw.adjust as object) } };
  // Earlier layers had no movement group. Unknown keys and malformed entries are still rejected.
  const migrate = (item: unknown) => {
    if (record(item) && record(item.layer) && !Object.hasOwn(item.layer, 'group')) item.layer.group = 0;
  };
  migrate(s.logo);
  for (const items of [s.pictures, s.labels, s.shapes]) if (Array.isArray(items)) items.forEach(migrate);
  if (!valid(s) || s.page >= Math.max(1, info.pageSizes.length)) return null;
  const references = new Set<number>();
  const file = (n: unknown) => {
    if (kind === 'project' && references.has(n as number)) return null;
    references.add(n as number);
    const f = extras[n as number];
    return f?.info?.type === 'image' ? f : null;
  };
  const ids = new Set<number>();
  for (const item of [...s.pictures, s.logo, ...s.labels, ...s.shapes]) {
    if (!item?.layer) continue;
    if (ids.has(item.layer.id)) return null;
    ids.add(item.layer.id);
  }
  for (const photo of s.pictures) {
    const f = file(photo.file);
    if (!f) return null;
    photo.file = f;
  }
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
  if (kind === 'project' && references.size !== extras.length) return null;
  return s;
}
