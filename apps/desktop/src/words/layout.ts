import type { CSSProperties } from 'vue';
import type { Place } from '@/notes/links/place';
import type { WordInput } from './inbox';
import type { Block } from './review';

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
}
export interface Grid {
  original?: boolean;
  rows: string[][];
  header: boolean;
  spans?: number[][];
  widths?: number[];
}
export interface Picture {
  data: string;
  description: string;
  width: number;
}
const links = new WeakMap<Grid, Place>();
export const linkOf = (grid: Grid) => links.get(grid);
export function tableBlock(grid: Grid, place?: Place): Block {
  if (place) links.set(grid, place);
  return { text: grid.rows.map((row) => row.join('\t')).join('\n'), locked: false, table: grid };
}
export function paragraph(b?: Block): b is Block {
  return !!b && !b.locked && !b.table && !b.picture;
}
export function heading(block: Block, level: number): Block {
  const next = { ...block, format: { ...block.format } };
  if (level) {
    next.heading = level;
    next.format.bold = true;
    next.format.size = level === 1 ? 20 : level === 2 ? 16 : 13;
  } else {
    delete next.heading;
    delete next.format.bold;
    delete next.format.size;
  }
  return next;
}
export function display(b: Block): CSSProperties {
  const f = b.format ?? {};
  const result: CSSProperties = {};
  if (f.bold !== undefined) result.fontWeight = f.bold ? 'bold' : 'normal';
  if (f.italic) result.fontStyle = 'italic';
  if (f.underline) result.textDecoration = 'underline';
  if (f.font) result.fontFamily = '"' + f.font + '",var(--font)';
  if (f.size) result.fontSize = f.size + 'pt';
  if (f.color) result.color = '#' + f.color;
  if (f.highlight && f.highlight !== 'none') {
    result.backgroundColor = f.highlight;
    if (!f.color) result.color = '#12171c';
  }
  if (f.align) result.textAlign = f.align === 'both' ? 'justify' : f.align;
  if (f.spacing) result.lineHeight = String(f.spacing / 240);
  return result;
}
export function fromInput(input: WordInput): Block[] {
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
  if (input.rows)
    result.push(
      tableBlock({ header: true, rows: input.rows.map((row) => row.map((cell) => cell.replace(/\r\n?/g, '\n'))) }, input.place),
    );
  if (input.picture?.startsWith('data:image/png;base64,'))
    result.push({ text: '', locked: false, picture: { data: input.picture.slice(22), width: 480, description: input.name } });
  return result;
}
