import type { Look } from './review';

const known = new Map<string, number | undefined>();
/** The height of a line of this font, as a part of the size of its letters. Word and the PDF count their line spacing from
 * it. A window without a layout does not know it. */
export function natural(family: string): number | undefined {
  if (known.has(family)) return known.get(family);
  if (typeof document === 'undefined' || !document.body) return;
  const probe = document.createElement('div');
  Object.assign(probe.style, {
    position: 'absolute',
    visibility: 'hidden',
    font: '10000px ' + family,
    lineHeight: 'normal',
    whiteSpace: 'pre',
  });
  probe.textContent = 'x';
  document.body.append(probe);
  const height = probe.offsetHeight / 10000;
  probe.remove();
  const found = height > 0 ? height : undefined;
  known.set(family, found);
  return found;
}
const LETTERS = 'the quick brown fox jumps over the lazy dog 0123456789';
const gaps = new Map<string, number>();
let pen: CanvasRenderingContext2D | null | undefined;
/** Some systems round the size of letters down, at every zoom to another one. A line is then a little shorter than in Word
 * and in the PDF, and sometimes has a word too many. This much room between letters, in pixels, gives it back. */
export function evened(look: Look, family: string, scale: number): number {
  if (!look.sizePt || look.vertAlign || typeof document === 'undefined') return 0;
  const size = (look.sizePt * 4) / 3,
    face = `${look.italic ? 'italic' : 'normal'} ${look.bold ? 700 : 400} `,
    key = face + size * scale + family;
  let gap = gaps.get(key);
  if (gap === undefined) {
    pen ??= document.createElement('canvas').getContext?.('2d');
    if (!pen) return 0;
    const width = (px: number) => {
      // A canvas knows no variables.
      pen!.font = `${face}${px}px ${family.replace(/,\s*var\([^)]*\)/g, '')}`;
      return pen!.measureText(LETTERS).width / px;
    };
    // Rounding does not matter for very large letters.
    const missing = (width(1000) - width(size * scale)) / LETTERS.length;
    // More than this is no rounding.
    gap = Math.abs(missing) < 0.005 ? Math.round(missing * size * 1e5) / 1e5 : 0;
    gaps.set(key, gap);
  }
  return gap;
}
/** Fonts that arrive later have other sizes. */
export const forget = () => {
  known.clear();
  gaps.clear();
};

const round = (n: number) => Math.round(n * 1e5) / 1e5;
/** The line height of these letters for the page. */
export function lineCss(look: Look, family: string): string | undefined {
  const own = natural(family),
    wanted = look.lineHeight;
  if (!wanted) return own ? String(round(own)) : undefined;
  if (wanted.endsWith('pt')) return look.lineLeast && own ? `max(${wanted}, ${round(own)}em)` : wanted;
  return own ? String(round(Number(wanted) * own)) : wanted;
}
