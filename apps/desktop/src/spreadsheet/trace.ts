import { columnName } from '@/components/grid/grid';
import { area } from './figure';
import { references } from './functions';
import type { SheetTab } from './tabs';

type Input = {
  text: string;
  /** Where a click leads. */
  target?: string;
  /** The name of the sheet in the file, by which its cells are read. */
  source?: string;
  local: boolean;
  box: NonNullable<ReturnType<typeof area>>;
};

export const sheetTarget = (sheet: string, cell: string) => `'${sheet.replaceAll("'", "''")}'!${cell}`;

/** A place in the search: a sheet by its number, and how many of its formulas are done. */
interface Place {
  sheet: number;
  after: number;
}
export interface UsesPage {
  hits: string[];
  /** The name of the sheet in the file. */
  sheet: string;
  checked: number;
  total: number;
  skipped: number;
  /** The sheet has more formulas than are looked at. */
  limited?: boolean;
  unread?: boolean;
  sheets: number;
  next: Place | null;
}
export type Scan = (params: { uses: Place & { address: string } }) => Promise<UsesPage | undefined>;
/** Links that are kept. All others are counted. */
const LINKS = 500;

export interface Uses {
  sheets: { name: string; hits: string[]; count: number }[];
  /** Formulas looked at, matches, and formulas that could not be read. */
  checked: number;
  count: number;
  shown: number;
  skipped: number;
  limited: string[];
  unread: string[];
}
/** Asks for every sheet in short steps. Only one short request can outlive a cancellation. */
export async function dependents(
  address: string,
  scan: Scan,
  progress: (now: { checked: number; sheet: number; sheets: number }) => boolean,
): Promise<Uses | undefined> {
  const all: Uses = { sheets: [], checked: 0, count: 0, shown: 0, skipped: 0, limited: [], unread: [] };
  let before = 0;
  for (let at: Place = { sheet: 0, after: 0 }; ;) {
    const page = await scan({ uses: { address, ...at } });
    if (!progress({ checked: before + (page?.checked ?? at.after), sheet: at.sheet + 1, sheets: page?.sheets ?? 0 })) return;
    const next = page?.next;
    const same = next?.sheet === at.sheet;
    if (!page || (next && !(same ? next.after > at.after : next.sheet === at.sheet + 1)))
      throw Error('The workbook changed. Check this cell again.');
    all.skipped += page.skipped;
    all.count += page.hits.length;
    if (page.hits.length) {
      let own = all.sheets.find((s) => s.name === page.sheet);
      if (!own) all.sheets.push((own = { name: page.sheet, hits: [], count: 0 }));
      const kept = page.hits.slice(0, LINKS - all.shown);
      own.hits.push(...kept);
      own.count += page.hits.length;
      all.shown += kept.length;
    }
    if (!same) {
      before += page.checked;
      if (page.limited) all.limited.push(page.sheet);
      if (page.unread) all.unread.push(page.sheet);
    }
    if (!next) {
      all.checked = before;
      return all;
    }
    at = next;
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
    const source = tab?.removed ? undefined : tab?.source;
    const target = tab && source ? sheetTarget(tab.name, first) : undefined;
    inputs.set(text, { text, box, target, source, local: !!target && name.toLowerCase() === sheet.toLowerCase() });
  }
  return { parts, inputs: [...inputs.values()] };
}

type Trace = NonNullable<ReturnType<typeof precedents>>;
/** Cells of any sheet by their addresses in the file, each with its kind, its value and whether that is unconfirmed. */
export type ReadInputs = (
  inputs: { sheet: string; area: [number, number, number, number] }[],
) => Promise<{ values: [string, string, boolean][][] } | undefined>;
const INPUTS = 500;

function numericValue(kind: string, raw: string) {
  if (kind !== 'number' || raw.length > 128 || !/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(raw.trim())) return;
  const n = Number(raw);
  if (Number.isFinite(n)) return n;
}
export const numberOf = (cell: { kind: string; raw: string }) => numericValue(cell.kind, cell.raw);

/** Reads the named cells as they are in the workbook, also those that are hidden or on other sheets. */
export async function traceInputs(inputs: Input[], read: ReadInputs) {
  let count = 0;
  const wanted = inputs.map(({ box, source, text }) => {
    if (!source) throw Error(`${text} is on a sheet that is not in this workbook.`);
    count += (box.lastRow - box.firstRow + 1) * (box.lastColumn - box.firstColumn + 1);
    if (count > INPUTS) throw Error(`Steps are available for up to ${INPUTS} input cells.`);
    return {
      sheet: source,
      area: [box.firstRow, box.firstColumn, box.lastRow, box.lastColumn] as [number, number, number, number],
    };
  });
  const values = new Map<string, number[]>();
  if (!wanted.length) return values;
  const found = await read(wanted);
  if (found?.values.length !== inputs.length) throw Error('The workbook changed. Select the formula again.');
  for (const [i, { text, box }] of inputs.entries()) {
    const cells = found.values[i]!,
      wide = box.lastColumn - box.firstColumn + 1;
    if (cells.length !== wide * (box.lastRow - box.firstRow + 1)) throw Error('The workbook changed. Select the formula again.');
    const numbers = cells.flatMap(([kind, raw, doubtful], j) => {
      // Functions leave out the empty cells of a range.
      if (!raw && !doubtful && cells.length > 1 && kind === 'text') return [];
      const n = numericValue(kind, raw);
      if (doubtful || n === undefined) {
        const at = columnName(box.firstColumn + (j % wide)) + (box.firstRow + Math.floor(j / wide));
        const bang = text.lastIndexOf('!');
        throw Error(`${text.slice(0, bang + 1)}${at} needs a confirmed number to show steps.`);
      }
      return [n];
    });
    values.set(text, numbers);
  }
  return values;
}

/** A long list of numbers with its middle left out. */
const listed = (ns: number[]) =>
  ns.length > 40 ? `${ns.slice(0, 20).join(', ')}, … ${ns.length - 21} more …, ${ns.at(-1)}` : ns.join(', ');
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
      lines.push(`${text} = ${ns.length ? listed(ns) : 'no numbers'}`);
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
      if (Array.isArray(next) && next.length !== 1) {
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
    return record(`${t}(${listed(args)})`, n);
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
