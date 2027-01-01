import { toRaw, type CSSProperties } from 'vue';
import type { Place } from '@/notes/links/place';
import { words } from './clean';
import type { WordInput } from './inbox';
import { lineCss } from './metrics';
import type { Block, Look, Book, BorderLook, PageLook, Paper } from './review';

export interface Appearance {
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  font?: string;
  size?: number;
  color?: string;
  highlight?: string;
  align?: 'left' | 'right' | 'center' | 'both';
  spacing?: number;
  pageBreak?: boolean;
  strike?: boolean;
  position?: 'superscript' | 'subscript';
  /** Twentieths of a point, as Word writes them. */
  indent?: number;
  right?: number;
  /** The first line begins this much further in, or further out. */
  first?: number;
  before?: number;
  after?: number;
}
const whole = ['align', 'spacing', 'pageBreak', 'indent', 'right', 'first', 'before', 'after'] as const;
/** What belongs to the whole paragraph, and what belongs to its words. A name stays when its value is taken away. */
export function parts(format: Appearance = {}): [paragraph: Appearance, words: Appearance] {
  const all = Object.entries(format),
    own = (key: string) => (whole as readonly string[]).includes(key);
  return [Object.fromEntries(all.filter(([k]) => own(k))), Object.fromEntries(all.filter(([k]) => !own(k)))];
}
/** The size of heading 1, 2 and the smaller ones, in points. */
export const headingSize = (level: number) => (level === 1 ? 20 : level === 2 ? 16 : 13);
export interface Grid {
  original?: boolean;
  rows: string[][];
  header: boolean;
  spans?: number[][];
  widths?: number[];
  design?: TableDesign;
}
export interface TableDesign {
  /** Percentage of the available text width. Omitted on older, fixed-width tables. */
  width?: number;
  position?: '' | 'center' | 'right';
  borders?: '' | 'rows' | 'none';
  heading?: '' | '1E3A5F' | '115E59' | '63396B';
  striped?: boolean;
  /** Space on each side, in points. */
  padding?: number;
  vertical?: '' | 'center' | 'bottom';
  columns?: ('' | 'center' | 'right')[];
  keepRows?: boolean;
}
export interface Picture {
  data: string;
  description: string;
  width: number;
  /** How the words go around it. Without it the picture stands in the line. `kept` is a setting of the file. */
  wrap?: string;
  align?: string;
  /** At the top or bottom of the text on the page, or else beside its paragraph. */
  vertical?: string;
  /** A picture of the file. Its bytes stay there, and `data` is only a small copy to look at. */
  original?: boolean;
}
// Undo restores the grid object itself. Its source stays out of the document and its saved drafts.
const sources = new WeakMap<Grid, Place | 'copy'>();
export const spreadsheetCopy = (grid: Grid) => sources.get(toRaw(grid)) === 'copy';
export function linkOf(grid: Grid) {
  const source = sources.get(toRaw(grid));
  return source === 'copy' ? undefined : source;
}
// Review the same values that clean() will keep. A later cleanup must not replace the linked grid.
export const tableRows = (rows: string[][]) => rows.map((row) => row.map((cell) => words(cell).replace(/\t/g, ' ')));
export function tableBlock(grid: Grid, source?: Place | 'copy'): Block {
  if (source) {
    grid = { ...grid, rows: tableRows(grid.rows) };
    sources.set(
      grid,
      source === 'copy'
        ? source
        : {
            ...source,
            reading: source.reading && { ...source.reading },
            table: grid.rows,
          },
    );
  }
  return { text: grid.rows.map((row) => row.join('\t')).join('\n'), locked: false, table: grid };
}
export function paragraph(b?: Block): b is Block {
  return !!b && !b.locked && !b.table && !b.picture && !b.contents;
}
/** `styled` says that the document has a style for this heading. Without one its look is written with the words. */
export function heading(block: Block, level: number, styled = false): Block {
  const old = block.heading;
  const own = (f?: Appearance) => !!old && f?.bold === true && f.size === headingSize(old);
  const change = (f: Appearance | undefined): Appearance => {
    const next = { ...f };
    if (level || own(f)) {
      delete next.bold;
      delete next.size;
    }
    if (level && !styled) Object.assign(next, { bold: true, size: headingSize(level) });
    return next;
  };
  const next: Block = { ...block, format: change(block.format) };
  if (block.runs?.length) {
    next.format = parts(block.format)[0];
    next.runs = block.runs.map((r) => ({ ...r, format: change(r.format) }));
  }
  if (level) next.heading = level;
  else delete next.heading;
  return next;
}
const RIGHT = /^[^\p{L}]*[\p{Script=Arabic}\p{Script=Hebrew}\p{Script=Syriac}\p{Script=Thaana}\p{Script=Nko}]/u;
export const startsRight = (text: string): boolean => RIGHT.test(text);
/** A paragraph of a file runs the way the file says. A new one follows its first letter. */
export function fromRight(b: Block, base?: Look): boolean {
  return b.source === undefined && b.like === undefined ? RIGHT.test(b.text) : !!base?.rtl;
}
/** Word calls the side where the lines start "left", also where that is the right side of the paper. It works both ways. */
export function turned<T extends { align?: string }>(look: T, rtl: boolean): T {
  const other = { left: 'right', right: 'left' }[look.align ?? ''];
  return rtl && other ? { ...look, align: other } : look;
}
const HIGHLIGHT_COLORS: Record<string, string> = {
  yellow: '#FFFF00',
  green: '#00FF00',
  cyan: '#00FFFF',
  magenta: '#FF00FF',
  blue: '#0000FF',
  red: '#FF0000',
  darkBlue: '#000080',
  darkCyan: '#008080',
  darkGreen: '#008000',
  darkMagenta: '#800080',
  darkRed: '#800000',
  darkYellow: '#808000',
  darkGray: '#808080',
  lightGray: '#C0C0C0',
  black: '#000000',
  white: '#FFFFFF',
};
const FONT_STACKS: Record<string, string> = {
  calibri: '"Calibri", "Carlito", "Segoe UI", "Liberation Sans", sans-serif',
  cambria: '"Cambria", "Caladea", "Georgia", "Liberation Serif", serif',
  'times new roman': '"Times New Roman", "Liberation Serif", Georgia, serif',
  georgia: '"Georgia", "Liberation Serif", serif',
  arial: '"Arial", "Liberation Sans", Helvetica, sans-serif',
  helvetica: '"Helvetica", "Arial", "Liberation Sans", sans-serif',
  verdana: '"Verdana", "DejaVu Sans", sans-serif',
  'courier new': '"Courier New", "Liberation Mono", ui-monospace, monospace',
  consolas: '"Consolas", "Liberation Mono", ui-monospace, monospace',
  // The PDF brings these fonts along. A computer without them has others whose letters are as wide.
  'liberation sans': '"Liberation Sans", "Arial", Helvetica, sans-serif',
  'liberation serif': '"Liberation Serif", "Times New Roman", serif',
  'liberation mono': '"Liberation Mono", "Courier New", monospace',
};
export function fontStack(font: string): string {
  const clean = font.replace(/["'\\;]/g, '').trim();
  if (!clean) return 'var(--font)';
  return FONT_STACKS[clean.toLowerCase()] ?? `"${clean}", var(--font)`;
}
function safeHex(value?: string): string | undefined {
  if (!value) return undefined;
  const raw = value.startsWith('#') ? value.slice(1) : value;
  return /^[0-9a-fA-F]{6}$/.test(raw) ? '#' + raw.toUpperCase() : undefined;
}
function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
}
function contrastInk(bg: string): string {
  const l = luminance(bg);
  const darkContrast = (l + 0.05) / (0.008 + 0.05);
  const lightContrast = 1.05 / (l + 0.05);
  return lightContrast > darkContrast ? '#ffffff' : '#12171c';
}
function highlightColor(value?: string): string | undefined {
  if (!value || value === 'none') return undefined;
  return HIGHLIGHT_COLORS[value] ?? safeHex(value) ?? value;
}
function borderCss(edge?: BorderLook): string | undefined {
  if (!edge) return undefined;
  const color = safeHex(edge.color) ?? '#000000';
  const style = ['solid', 'dotted', 'dashed', 'double'].includes(edge.style) ? edge.style : 'solid';
  return `${edge.widthPt}pt ${style} ${color}`;
}
export function mergeLook(base?: Look, over?: Look): Look {
  const out: Look = { ...(base ?? {}) };
  if (!over) return out;
  for (const [key, value] of Object.entries(over) as [keyof Look, unknown][]) {
    if (value !== undefined) (out as Record<string, unknown>)[key] = value;
  }
  return out;
}
export function directToLook(f?: Appearance): Look {
  if (!f) return {};
  const out: Look = {};
  if (f.bold !== undefined) out.bold = f.bold;
  if (f.italic !== undefined) out.italic = f.italic;
  if (f.underline !== undefined) out.underline = f.underline;
  if (f.font) out.font = f.font;
  if (f.size) out.sizePt = f.size;
  if (f.color) out.color = f.color;
  if (f.highlight !== undefined) out.highlight = f.highlight === 'none' ? undefined : highlightColor(f.highlight);
  if (f.align) out.align = f.align;
  if (f.spacing) out.lineHeight = String(f.spacing / 240);
  if (f.strike !== undefined) out.strike = f.strike;
  if (f.position) out.vertAlign = f.position === 'superscript' ? 'super' : 'sub';
  // The reader sends null for an inherited value. Only an explicit zero cancels the style.
  if (f.indent != null) out.indentLeftPt = f.indent / 20;
  if (f.right != null) out.indentRightPt = f.right / 20;
  if (f.first != null) out.indentFirstPt = f.first / 20;
  if (f.before != null) out.spaceBeforePt = f.before / 20;
  if (f.after != null) out.spaceAfterPt = f.after / 20;
  return out;
}
/** Browsers move pairs of letters together by themselves. A Word document says from which size on, and without it never. */
export const kernCss = (f: Look): CSSProperties => {
  const on = !!f.kernPt && (f.sizePt ?? 10) >= f.kernPt;
  return { fontKerning: on ? 'normal' : 'none', fontVariantLigatures: on ? 'normal' : 'no-common-ligatures' };
};
export function lookCss(look?: Look, mode: 'block' | 'inline' = 'inline'): CSSProperties {
  const f = look ?? {};
  const result: CSSProperties = {};
  if (f.bold !== undefined) result.fontWeight = f.bold ? 'bold' : 'normal';
  if (f.italic !== undefined) result.fontStyle = f.italic ? 'italic' : 'normal';
  const lines: string[] = [];
  if (f.underline) lines.push('underline');
  if (f.strike) lines.push('line-through');
  if (lines.length) result.textDecoration = lines.join(' ');
  else if (f.underline === false && f.strike === false) result.textDecoration = 'none';
  if (f.caps) result.textTransform = 'uppercase';
  if (f.smallCaps) result.fontVariantCaps = 'small-caps';
  if (f.spacingPt !== undefined) result.letterSpacing = f.spacingPt + 'pt';
  if (f.kernPt !== undefined) Object.assign(result, kernCss(f));
  if (f.vertAlign === 'super' || f.vertAlign === 'sub') {
    result.verticalAlign = f.vertAlign;
    result.fontSize = f.sizePt ? f.sizePt * 0.72 + 'pt' : '0.72em';
  } else if (f.sizePt) {
    result.fontSize = f.sizePt + 'pt';
  }
  if (f.font) result.fontFamily = fontStack(f.font);
  const ink = safeHex(f.color);
  if (ink) result.color = ink;
  const mark = highlightColor(f.highlight);
  const shade = safeHex(f.shading);
  const bg = mark ?? shade;
  if (bg) {
    result.backgroundColor = bg;
    if (!ink) result.color = contrastInk(bg);
  }
  if (f.align) result.textAlign = f.align === 'both' ? 'justify' : (f.align as CSSProperties['textAlign']);
  if (f.lineHeight || f.font) {
    const line = lineCss(f, fontStack(f.font ?? 'Calibri'));
    if (line) result.lineHeight = line;
  }
  if (mode === 'block') {
    if (f.spaceBeforePt !== undefined) result.marginTop = f.spaceBeforePt + 'pt';
    if (f.spaceAfterPt !== undefined) result.marginBottom = f.spaceAfterPt + 'pt';
    if (f.indentLeftPt !== undefined) result.paddingInlineStart = Math.max(0, f.indentLeftPt) + 'pt';
    if (f.indentRightPt !== undefined) result.paddingInlineEnd = Math.max(0, f.indentRightPt) + 'pt';
    if (f.indentFirstPt !== undefined) result.textIndent = f.indentFirstPt + 'pt';
    const top = borderCss(f.borderTop);
    const right = borderCss(f.borderRight);
    const bottom = borderCss(f.borderBottom);
    const left = borderCss(f.borderLeft);
    if (top) result.borderTop = top;
    if (right) result.borderRight = right;
    if (bottom) result.borderBottom = bottom;
    if (left) result.borderLeft = left;
    if ((top || right || bottom || left) && f.borderSpacePt !== undefined) {
      result.paddingBlock = f.borderSpacePt + 'pt';
    }
  }
  return result;
}
export function display(b: Block, base?: Look): CSSProperties {
  const merged = turned(mergeLook(base, directToLook(b.format)), fromRight(b, base));
  return lookCss(merged, 'inline');
}
export function blockStyle(b: Block, base?: Look): CSSProperties {
  const rtl = fromRight(b, base);
  const merged = turned(mergeLook(base, directToLook(b.format)), rtl);
  const css = lookCss(merged, 'block');
  const out: CSSProperties = { direction: rtl ? 'rtl' : 'ltr' };
  for (const key of [
    'marginTop',
    'marginBottom',
    'paddingInlineStart',
    'paddingInlineEnd',
    'textIndent',
    'textAlign',
    'borderTop',
    'borderRight',
    'borderBottom',
    'borderLeft',
    'paddingBlock',
    'backgroundColor',
  ] as const) {
    if (css[key] !== undefined) (out as Record<string, unknown>)[key] = css[key];
  }
  if (b.list) {
    delete out.paddingInlineStart;
    out.marginInlineStart = (b.list.level + 1) * 1.6 + 'em';
  }
  return out;
}
export function pageStyle(page?: PageLook, setup?: Paper, normal?: Look, book?: Book): CSSProperties {
  let widthPt = page?.widthPt ?? 595.3;
  let heightPt = page?.heightPt ?? 841.9;
  let marginPt: [number, number, number, number] = page?.marginPt ?? [72, 72, 72, 72];
  if (setup) {
    widthPt = setup.width / 20;
    heightPt = setup.height / 20;
    // The header and the footer stand in the margin, and keep the text at its distance by their own height.
    marginPt = [setup.head / 20, setup.right / 20, setup.foot / 20, (setup.left + setup.binding) / 20];
  }
  const bg = safeHex(book ? book.color : page?.background) ?? '#ffffff';
  const css: CSSProperties = {
    width: `${Math.round(widthPt * (96 / 72))}px`,
    minHeight: `${Math.round(heightPt * (96 / 72) * 0.65)}px`,
    padding: marginPt.map((v) => `${Math.round(v * 10) / 10}pt`).join(' '),
    backgroundColor: bg,
    color: safeHex(normal?.color) ?? '#1a1d24',
  };
  if (normal?.font) css.fontFamily = fontStack(normal.font);
  if (normal?.sizePt) css.fontSize = normal.sizePt + 'pt';
  Object.assign(css, kernCss(normal ?? {}));
  const line = lineCss(normal ?? {}, fontStack(normal?.font ?? 'Calibri'));
  if (line) css.lineHeight = line;
  return css;
}
/** The room above and below a paragraph, in points. Paragraphs of one kind can waive it between them. */
export function spaces(b: Block, look?: Look, before?: [Block, Look | undefined], next?: [Block, Look | undefined]) {
  const own = mergeLook(look, directToLook(b.format));
  const plain = !look || !Object.keys(look).length;
  const waived = (other?: [Block, Look | undefined]) =>
    !!own.contextual && !!other?.[1]?.contextual && other[0].heading === b.heading && !other[0].list === !b.list;
  return {
    before: waived(before) ? 0 : (own.spaceBeforePt ?? (plain && b.heading ? 14 : 0)),
    after: waived(next) ? 0 : (own.spaceAfterPt ?? (plain ? 8 : 0)),
  };
}
/** The border around the page, at the place where Word draws it. */
export function frame(paper?: Paper): CSSProperties {
  if (!paper?.border) return {};
  const look = { double: 'double', dashed: 'dashed', dotted: 'dotted' }[paper.border.style] ?? 'solid';
  return {
    outline: `${Math.max(1, Math.round(paper.border.width / 6))}px ${look} ${safeHex(paper.border.color) ?? '#1a1d24'}`,
    outlineOffset: '-32px',
  };
}
export function fromInput(input: WordInput): Block[] {
  if (input.blocks) return input.blocks;
  const result: Block[] = [];
  if (input.markdown) {
    for (const line of input.markdown.replace(/\r\n?/g, '\n').split('\n')) {
      const h = /^(#{1,6})\s+(.+)$/.exec(line);
      if (h) result.push(heading({ text: h[2]!, locked: false }, h[1]!.length));
      else if (/^\*\*[^*]+\*\*$/.test(line)) result.push({ text: line.slice(2, -2), locked: false, format: { bold: true } });
      else result.push({ text: line.replace(/^[-*]\s+/, '• '), locked: false });
    }
  }
  if (!result.length)
    result.push(
      input.lettersFrom
        ? { text: 'Dear ', locked: false }
        : heading({ text: input.name.replace(/\.docx$/i, ''), locked: false }, 1),
    );
  if (input.rows) result.push(tableBlock({ header: true, rows: input.rows }, input.place ?? 'copy'));
  if (input.picture?.startsWith('data:image/png;base64,'))
    result.push({ text: '', locked: false, picture: { data: input.picture.slice(22), width: 480, description: input.name } });
  return result;
}
