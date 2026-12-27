import type { Table } from '@/lib/studio/transform';

export const sampleAddress = (row: number) => `sample${row + 1}@example.test`;

/** The table has already resolved flattened fields and exact number spellings.
 * Use only the column shape for samples. No original value becomes sample data. */
export function sampleTable(source: Table): Table {
  const values = source.columns.map((name, index) => {
    const value = source.rows.find((row) => row[index])?.[index] ?? '';
    if (/e[-_ ]?mail|recipient/i.test(name) || /^[^\s@]+@[^\s@]+$/.test(value)) return sampleAddress;
    if (/^\d+$/.test(value)) {
      const width = Math.min(64, value.length);
      return (row: number) => String(row + 1).padStart(width, value[0] === '0' ? '0' : '7');
    }
    if (/^\d{4}-\d\d-\d\d$/.test(value)) return (row: number) => `2026-01-0${row + 1}`;
    if (/^(true|false)$/.test(value)) return (row: number) => String(row % 2 === 0);
    if (/^-?\d+(?:\.\d+)?(?:e[+-]?\d+)?$/i.test(value)) return (row: number) => (row + 1).toFixed(value.includes('.') ? 2 : 0);
    return (row: number) => `Sample ${row + 1}`;
  });
  return { columns: [...source.columns], rows: Array.from({ length: 5 }, (_, row) => values.map((make) => make(row))) };
}
