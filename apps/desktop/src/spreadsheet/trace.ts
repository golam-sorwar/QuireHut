import { columnName } from '@/components/grid/grid';
import { numericValue, type ReadCells } from './audit';
import { area } from './figure';
import { references } from './functions';
import type { SheetTab } from './tabs';

type Input = { text: string; target?: string; local: boolean; box: NonNullable<ReturnType<typeof area>> };

export const sheetTarget = (sheet: string, cell: string) => `'${sheet.replaceAll("'", "''")}'!${cell}`;

export interface DependentPage {
  checked: number;
  total: number;
  hits: string[];
  skipped: number;
  limited: boolean;
}
export type Scan = (params: { dependentOf: string; after: number }) => Promise<DependentPage | undefined>;

/** Keep just the first links. Only one short worker request can outlive a cancellation. */
export async function dependents(dependentOf: string, scan: Scan, progress: (checked: number) => boolean) {
  const hits: string[] = [];
  let after = 0,
    skipped = 0,
    total: number | undefined;
  for (let batch = 1; ; batch++) {
    const page = await scan({ dependentOf, after });
    if (!progress(page?.checked ?? after)) return;
    if (
      !page ||
      !Number.isSafeInteger(page.checked) ||
      page.checked <= after ||
      page.checked > page.total ||
      (total !== undefined && page.total !== total)
    )
      throw Error('The view changed. Check this cell again.');
    total = page.total;
    after = page.checked;
    skipped += page.skipped;
    const overflow = hits.length + page.hits.length > 100;
    hits.push(...page.hits.slice(0, 100 - hits.length));
    if (after === total || page.limited || hits.length === 100 || batch === 256)
      return { hits, checked: after, total, skipped, limited: overflow || after < total };
  }
}

/** A reference is only a link if we know which sheet and cell to open. */
export function precedents(formula: string, sheet: string, tabs: SheetTab[]) {
  const inputs = new Map<string, Input>();
  const parts = references(formula);
  // A structured or external reference can include something that looks like a local address.
  if (!parts.length || /[\[\]]/.test(formula)) return;
  for (const [i, { text, colour }] of parts.entries()) {
    if (colour === undefined) continue;
    const before = parts[i - 1]?.text.trimEnd() ?? '';
    const after = parts[i + 1]?.text.trimStart() ?? '';
    if (!/[=+\-*/^&<>,;(]$/.test(before) || (after && !/^[+\-*/^&<>=,;)%]/.test(after))) return;
    const bang = text.lastIndexOf('!');
    const name = bang < 0 ? sheet : text.slice(0, bang).replace(/^'|'$/g, '').replaceAll("''", "'");
    const box = area(text.slice(bang + 1));
    if (!box) return;
    const tab = tabs.find((t) => t.name.toLowerCase() === name.toLowerCase());
    const first = columnName(box.firstColumn) + box.firstRow;
    const target = tab?.source && !tab.removed && !tab.hidden ? sheetTarget(tab.name, first) : undefined;
    inputs.set(text, { text, box, target, local: !!target && name.toLowerCase() === sheet.toLowerCase() });
  }
  return { parts, inputs: [...inputs.values()] };
}

type Trace = NonNullable<ReturnType<typeof precedents>>;
type Position = (source: number) => Promise<number | null | undefined>;

/** Read only named cells. In a sorted or filtered view, adjacent source rows need not be adjacent here. */
export async function traceInputs(
  inputs: Input[],
  columns: number[],
  position: Position,
  read: ReadCells,
  current: () => boolean,
) {
  const needed = new Map<number, Set<number>>();
  let count = 0;
  for (const { box, local } of inputs) {
    if (!local) throw Error('Steps need visible inputs on this sheet.');
    count += (box.lastRow - box.firstRow + 1) * (box.lastColumn - box.firstColumn + 1);
    if (count > 64) throw Error('Steps are available for up to 64 input cells.');
    for (let r = box.firstRow; r <= box.lastRow; r++) {
      const row = needed.get(r) ?? new Set<number>();
      for (let c = box.firstColumn; c <= box.lastColumn; c++) row.add(c);
      needed.set(r, row);
    }
  }
  const numbers = new Map<string, number>();
  for (const [source, cols] of needed) {
    const visible = [...cols].map((c) => columns.indexOf(c) + 1);
    const row = await position(source);
    if (!current()) return;
    if (!row || visible.includes(0)) throw Error('An input is hidden, filtered out or outside this view.');
    const data = await read([row], visible);
    if (!current()) return;
    const line = data?.[0];
    if (line?.row !== row || line.source !== source || line.cells?.length !== cols.size || line.styles.length !== cols.size)
      throw Error('The view changed. Select the formula again.');
    for (const [i, column] of [...cols].entries()) {
      const at = columnName(column) + source;
      const [kind, raw] = line.cells[i]!;
      const n = numericValue(kind, raw);
      if (line.styles[i]?.[2] || n === undefined) throw Error(`${at} needs a confirmed number to show steps.`);
      numbers.set(at, n);
    }
  }
  const values = new Map<string, number[]>();
  for (const { text, box } of inputs) {
    const cells: number[] = [];
    for (let r = box.firstRow; r <= box.lastRow; r++)
      for (let c = box.firstColumn; c <= box.lastColumn; c++) cells.push(numbers.get(columnName(c) + r)!);
    values.set(text, cells);
  }
  return values;
}

/** Explain a small numeric subset, never run formula text or replace the workbook's result. */
export function steps(trace: Trace, values: Map<string, number[]>, expected: number) {
  const unsupported = Error('Steps support numbers, +, −, ×, ÷, parentheses, SUM, MIN, MAX, AVERAGE and COUNT.');
  const tokens: (string | number[])[] = [];
  const lines: string[] = [];
  for (const [i, { text, colour }] of trace.parts.entries()) {
    if (colour !== undefined) {
      const ns = values.get(text);
      if (!ns) throw unsupported;
      tokens.push(ns);
      lines.push(`${text} = ${ns.join(', ')}`);
    } else {
      const part = i === 0 ? text.slice(1) : text;
      tokens.push(...(part.toUpperCase().match(/(?:\d+\.?\d*|\.\d+)(?:E[+-]?\d+)?|[A-Z]+|\S/g) ?? []));
    }
  }
  if (tokens.length > 128) throw Error('This formula has too many parts to show steps.');
  let at = 0;
  function record(label: string, n: number) {
    if (!Number.isFinite(n)) throw unsupported;
    lines.push(`${label} = ${n}`);
    return n;
  }
  function atom(): number {
    const t = tokens[at++];
    if (Array.isArray(t) && t.length === 1) return t[0]!;
    if (typeof t !== 'string') throw unsupported;
    if (t === '-' || t === '+') return (t === '-' ? -1 : 1) * atom();
    if (Number.isFinite(Number(t))) return Number(t);
    if (t === '(') {
      const n = expression();
      if (tokens[at++] !== ')') throw unsupported;
      return n;
    }
    if (!['SUM', 'MIN', 'MAX', 'AVERAGE', 'COUNT'].includes(t) || tokens[at++] !== '(') throw unsupported;
    const args: number[] = [];
    for (;;) {
      const next = tokens[at];
      if (Array.isArray(next) && next.length > 1) {
        args.push(...next);
        at++;
      } else args.push(expression());
      if (tokens[at] !== ',' && tokens[at] !== ';') break;
      at++;
    }
    if (tokens[at++] !== ')') throw unsupported;
    const sum = args.reduce((a, b) => a + b, 0);
    const n =
      t === 'SUM'
        ? sum
        : t === 'MIN'
          ? Math.min(...args)
          : t === 'MAX'
            ? Math.max(...args)
            : t === 'COUNT'
              ? args.length
              : sum / args.length;
    return record(`${t}(${args.join(', ')})`, n);
  }
  function product() {
    let n = atom();
    while (tokens[at] === '*' || tokens[at] === '/') {
      const times = tokens[at++] === '*',
        b = atom();
      n = record(`${n} ${times ? '×' : '÷'} ${b}`, times ? n * b : n / b);
    }
    return n;
  }
  function expression() {
    let n = product();
    while (tokens[at] === '+' || tokens[at] === '-') {
      const plus = tokens[at++] === '+',
        b = product();
      n = record(`${n} ${plus ? '+' : '−'} ${b}`, plus ? n + b : n - b);
    }
    return n;
  }
  const result = expression();
  if (at !== tokens.length) throw unsupported;
  if (result !== expected) throw Error('These steps do not match the workbook result. Check the formula before relying on it.');
  return lines;
}
