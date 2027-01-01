/** Earlier values of linked data. They stay on this computer, and only while recent files are kept. */
import type { HandOffSource } from '@/bindings/HandOffSource';
import type { LinkedCellChange } from '@/bindings/LinkedCellChange';
import type { LinkedDataAsk } from '@/bindings/LinkedDataAsk';
import type { LinkedDifference } from '@/bindings/LinkedDifference';
import type { LinkedSnapshot } from '@/bindings/LinkedSnapshot';
import { call } from '@/lib/bridge';

const ask = <T>(ask: LinkedDataAsk) => call('linkedData', { ask }) as Promise<T>;
/** Answers whether the values were kept. With recent files off they are not. */
export const keepValues = (key: string, source: HandOffSource, rows: string[][]) =>
  ask<boolean>({ act: 'keep', key, snapshot: { id: crypto.randomUUID(), taken: Date.now(), source, rows } });
export const earlierValues = (key: string) => ask<LinkedSnapshot[]>({ act: 'list', key });

/** How many differing cells are listed. The others are counted. */
export const listed = 500;
/** What differs between two tables, cell by cell from the first one. */
export function compareRows(before: string[][], after: string[][], most = listed): LinkedDifference {
  const cells: LinkedCellChange[] = [];
  let more = 0;
  for (let row = 0; row < Math.max(before.length, after.length); row++) {
    const old = before[row],
      next = after[row];
    for (let column = 0; column < Math.max(old?.length ?? 0, next?.length ?? 0); column++) {
      const a = old?.[column] ?? null,
        b = next?.[column] ?? null;
      if (a === b) continue;
      if (cells.length < most) cells.push({ row, column, before: a, after: b });
      else more++;
    }
  }
  return {
    cells,
    addedRows: Math.max(0, after.length - before.length),
    removedRows: Math.max(0, before.length - after.length),
    more,
  };
}
export const isSame = (d: LinkedDifference) => !d.cells.length && !d.addedRows && !d.removedRows;
