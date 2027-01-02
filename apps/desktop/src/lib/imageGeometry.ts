/** A cover is measured in cropped pixels. A crop is measured in straightened pixels.
 * Do all boundary checks before writing, so a failed placement never drops a cover. */
import type { Area } from '@/bindings/Area';
import type { Point } from '@/bindings/Point';
import { flat, moved, type Studio } from './studio';

type Direction = keyof typeof moved;
function bounds({ x, y, w, h }: Area, W: number, H: number, d: Direction): Area {
  if (d === 'right') return { x: H - y - h, y: x, w: h, h: w };
  if (d === 'left') return { x: y, y: W - x - w, w: h, h: w };
  if (d === 'h') return { x: W - x - w, y, w, h };
  return { x, y: H - y - h, w, h };
}
const inside = (a: Area, w: number, h: number) => a.x >= 0 && a.y >= 0 && a.x + a.w <= w && a.y + a.h <= h;
// Match the native overlay constraints before applying a reversible geometry change.
const allowedWidth = (width: number) => width >= 0.005 && width <= 4;
const photos = (s: Studio) => (s.logo ? [s.logo, ...s.pictures] : s.pictures);
export const hasMarks = (s: Studio) =>
  !!(s.hide.areas.length || s.shapes.length || s.labels.length || s.logo || s.pictures.length);

export function transform(s: Studio, width: number, height: number, d: Direction) {
  const [W, H] = flat(width, height, s),
    w = s.crop?.w ?? W,
    h = s.crop?.h ?? H;
  const rotate = d === 'right' || d === 'left';
  const next = {
    turn: rotate ? (s.turn + ((d === 'right') !== (s.flipH !== s.flipV) ? 90 : 270)) % 360 : s.turn,
    flipH: d === 'h' ? !s.flipH : s.flipH,
    flipV: d === 'v' ? !s.flipV : s.flipV,
    sheet: s.sheet && moved[d](s.sheet),
    crop: s.crop && bounds(s.crop, W, H, d),
  };
  // Floating point perspective corrections can round to a different pixel.
  const [tw, th] = flat(width, height, { ...s, ...next });
  if ((next.crop || hasMarks(s)) && (tw !== (rotate ? H : W) || th !== (rotate ? W : H))) return false;
  const areas = s.hide.areas.map((a) => bounds(a, w, h, d));
  if (areas.some((a) => !inside(a, rotate ? h : w, rotate ? w : h))) return false;
  const point = ({ x, y }: Point) => {
    if (d === 'right') return { x: 1 - y, y: x };
    if (d === 'left') return { x: y, y: 1 - x };
    return d === 'h' ? { x: 1 - x, y } : { x, y: 1 - y };
  };
  const photosToMove = photos(s);
  if (rotate && (s.labels.some((l) => (l.size * h) / w > 10) || photosToMove.some((l) => !allowedWidth((l.width * w) / h))))
    return false;
  Object.assign(s, next);
  s.hide.areas = areas;
  for (const shape of s.shapes) shape.points = shape.points.map(point);
  for (const item of [...s.labels, ...photosToMove]) {
    Object.assign(item, point(item));
    // Keep lettering readable when mirrored. Turn the whole object on quarter turns.
    if (rotate) {
      item.angle = ((item.angle + (d === 'right' ? 630 : 450)) % 360) - 180;
      if ('size' in item) item.size = (item.size * h) / w;
      else item.width = (item.width * w) / h;
    } else item.angle = -item.angle;
  }
  if (rotate && s.size && s.locked) s.size = { w: s.size.h, h: s.size.w };
  return true;
}

/** Preserve every placement in source pixels. Reject a crop that cuts through a protected area. */
export function recrop(s: Studio, W: number, H: number, crop: Area | null) {
  const all = { x: 0, y: 0, w: W, h: H },
    a = s.crop ?? all,
    b = crop ?? all;
  const dx = a.x - b.x,
    dy = a.y - b.y;
  const areas = s.hide.areas.map((r) => ({ ...r, x: r.x + dx, y: r.y + dy }));
  if (areas.some((r) => !inside(r, b.w, b.h))) return false;
  const point = (p: Point) => ({ x: (p.x * a.w + dx) / b.w, y: (p.y * a.h + dy) / b.h });
  const valid = (p: Point) => {
    const { x, y } = point(p);
    return x >= 0 && y >= 0 && x <= 1 && y <= 1;
  };
  const scale = Math.min(a.w, a.h) / Math.min(b.w, b.h);
  if (
    s.shapes.some((r) => !r.points.every(valid) || r.width * scale > 0.5) ||
    s.labels.some((l) => !valid(l) || (l.size * a.h) / b.h > 1) ||
    photos(s).some((p) => !valid(p) || !allowedWidth((p.width * a.w) / b.w))
  )
    return false;
  s.crop = crop;
  s.hide.areas = areas;
  for (const shape of s.shapes) {
    shape.points = shape.points.map(point);
    shape.width *= scale;
  }
  for (const item of [...s.labels, ...photos(s)]) {
    Object.assign(item, point(item));
    if ('size' in item) item.size = (item.size * a.h) / b.h;
    else item.width = (item.width * a.w) / b.w;
  }
  return true;
}
