import { typed, type Edit } from './edit';

export const marks = {
  ',': 'Comma',
  ';': 'Semicolon',
  ' ': 'Space',
  '\t': 'Tab',
  '|': 'Upright line',
  own: 'Own character',
} as const;
/** The parts of each text. A part in quotation marks can have the mark inside. */
export function splitTexts(texts: string[], mark: string): string[][] {
  if (!mark) throw Error('Choose the character that stands between the parts.');
  return texts.map((text) => {
    const parts: string[] = [];
    let now = '',
      quoted = false;
    for (let i = 0; i < text.length; i++) {
      if (text[i] === '"' && (quoted || !now.trim())) {
        if (quoted && text[i + 1] === '"') now += text[++i];
        else {
          quoted = !quoted;
          if (quoted) now = '';
        }
      } else if (!quoted && text.startsWith(mark, i)) {
        parts.push(now.trim());
        now = '';
        i += mark.length - 1;
        // Several spaces are one gap.
        if (mark === ' ') while (text[i + 1] === ' ') i++;
      } else now += text[i];
    }
    parts.push(now.trim());
    return parts;
  });
}
type Cell = { kind: string; raw: string; formula: string | null };
/** Moves the rows that stay together. The first of equal rows stays, and the cells below become empty. */
export function withoutRepeats(
  rows: Cell[][],
  keys: number[],
  at: { row: number; column: number },
): { gone: number; edits: Edit[] } {
  if (!keys.length) throw Error('Choose at least one column to compare.');
  if (rows.some((row) => row.some((c) => c.formula)))
    throw Error('These cells have formulas. Paste their values first, with Paste special.');
  const seen = new Set<string>();
  const stay = rows.filter((row) => {
    if (row.every((c) => !c.raw.trim())) return true;
    const key = JSON.stringify(keys.map((k) => row[k]!.raw.trim().toLowerCase()));
    return !seen.has(key) && !!seen.add(key);
  });
  const edits: Edit[] = [];
  rows.forEach((old, i) =>
    old.forEach((cell, j) => {
      const next = stay[i]?.[j];
      if (next === cell || (next?.raw === cell.raw && next.kind === cell.kind) || (!next && !cell.raw)) return;
      edits.push({ row: at.row + i, column: at.column + j, ...valueOf(next?.kind ?? 'text', next?.raw ?? '') });
    }),
  );
  return { gone: rows.length - stay.length, edits };
}
/** A value as it is written into a cell again. */
export function valueOf(kind: string, raw: string): Pick<Edit, 'kind' | 'value'> {
  if (!raw) return { kind: 'clear', value: '' };
  if (kind === 'number' && Number.isFinite(Number(raw))) return { kind: 'number', value: raw };
  if (kind === 'boolean') return { kind: 'boolean', value: /^(1|true)$/i.test(raw) ? 'TRUE' : 'FALSE' };
  if (kind === 'date') return typed(raw, true);
  return { kind: 'text', value: raw };
}
