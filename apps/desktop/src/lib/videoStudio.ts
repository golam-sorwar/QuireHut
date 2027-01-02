import type { Values } from './tools';

export const videoControlKeys = new Set([
  'crop',
  'cropX',
  'cropY',
  'fit',
  'rotation',
  'flipHorizontal',
  'flipVertical',
  'speed',
  'mute',
]);
const ratios: Record<string, number> = { portrait: 9 / 16, square: 1, landscape: 16 / 9 };

/** A guide on the unmodified player, in source coordinates. Offsets in the recipe
 * belong to the turned and flipped picture. Only one axis ever has spare space. */
export function cropGuide(v: Values, aspect: number) {
  const ratio = ratios[String(v.crop)] ?? aspect;
  const turned = v.rotation === 'right' || v.rotation === 'left';
  const target = turned ? 1 / ratio : ratio;
  const horizontal = aspect >= target;
  const key = horizontal !== turned ? 'cropX' : 'cropY';
  const facingBack = v.rotation === 'half' || v.rotation === (horizontal ? 'left' : 'right');
  const reverse = !!v[key === 'cropX' ? 'flipHorizontal' : 'flipVertical'] !== facingBack;
  const size = horizontal ? target / aspect : aspect / target;
  const along = (percent: number) => (reverse ? 100 - percent : percent);
  const position = along(Math.min(100, Math.max(0, Number(v[key] ?? 50))));
  return { key, horizontal, size, position, along };
}
