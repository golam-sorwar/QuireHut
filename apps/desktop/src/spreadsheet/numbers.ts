import { block, typed, type Edit } from './edit';

/** How numbers and dates of one file are typed and shown on this computer. The cells themselves keep their values. */
export interface Numbers {
  decimal: '.' | ',';
  group: ',' | '.' | ' ' | "'" | '';
  dates: 'ymd' | 'd.m.y' | 'd/m/y' | 'm/d/y';
}
export const usual: Numbers = { decimal: '.', group: ',', dates: 'ymd' };
export const isUsual = (n: Numbers) => n.decimal === '.' && n.group === ',' && n.dates === 'ymd';
export const dateForms: [Numbers['dates'], string][] = [
  ['ymd', '2024-03-15'],
  ['d.m.y', '15.03.2024'],
  ['d/m/y', '15/03/2024'],
  ['m/d/y', '03/15/2024'],
];
/** What was kept for a file. Anything unknown counts as the usual form. */
export function readNumbers(raw: unknown): Numbers {
  const n = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const decimal = n.decimal === ',' ? ',' : '.';
  const groups = [',', '.', ' ', "'", ''].filter((g) => g !== decimal);
  return {
    decimal,
    group: (groups.includes(n.group as string) ? n.group : decimal === ',' ? '.' : ',') as Numbers['group'],
    dates: dateForms.find(([form]) => form === n.dates)?.[0] ?? 'ymd',
  };
}
const spaces = /[ \u00a0\u202f]/g;
/** The number as a workbook keeps it, or nothing when the text is not one in this form. Signs for thousands count only
 * where they belong, so 1.5 is no number in a file with a decimal comma. */
function numberIn(text: string, n: Numbers): string | undefined {
  const at = text.indexOf(n.decimal);
  const whole = at < 0 ? text : text.slice(0, at),
    rest = at < 0 ? undefined : text.slice(at + 1);
  if (rest !== undefined && !/^\d+$/.test(rest)) return;
  const sign = whole.startsWith('-') ? '-' : '';
  let digits = whole.slice(sign.length);
  if (n.group === ' ') digits = digits.replace(spaces, ' ');
  if (!/^(?:0|[1-9]\d*)$/.test(digits)) {
    const groups = n.group ? digits.split(n.group) : [];
    if (groups.length < 2 || !/^[1-9]\d{0,2}$/.test(groups[0]!) || !groups.slice(1).every((g) => /^\d{3}$/.test(g))) return;
    digits = groups.join('');
  }
  return digits.length + (rest?.length ?? 0) > 15 ? undefined : sign + digits + (rest === undefined ? '' : '.' + rest);
}
/** The day as 2024-03-15. A year needs four digits, as two can mean different ones. */
function dateIn(text: string, form: Numbers['dates']): string | undefined {
  if (/^\d{4}-\d{2}-\d{2}$/.test(text)) return text;
  const m = /^(\d{1,4})([./-])(\d{1,2})\2(\d{1,4})$/.exec(text);
  if (!m) return;
  const [a, b, c] = [m[1]!, m[3]!, m[4]!];
  const [year, month, day] = form === 'ymd' ? [a, b, c] : form === 'm/d/y' ? [c, a, b] : [c, b, a];
  if (year.length !== 4 || month.length > 2 || day.length > 2) return;
  return [year, month.padStart(2, '0'), day.padStart(2, '0')].join('-');
}
/** What a typed or pasted text means in this file. */
export function readTyped(text: string, allowFormula: boolean, n: Numbers = usual): Pick<Edit, 'kind' | 'value'> {
  const plain = typed(text, allowFormula);
  if (isUsual(n) || !text || !['number', 'text', 'date'].includes(plain.kind!)) return plain;
  if (allowFormula && text.startsWith("'")) return plain;
  if (allowFormula) {
    const day = dateIn(text, n.dates),
      read = day ? typed(day, true) : undefined;
    if (read?.kind === 'date') return read;
  }
  const number = numberIn(text, n);
  return number === undefined ? { kind: 'text', value: text } : { kind: 'number', value: number };
}
/** A number in the words of the workbook, such as 1,234.56, in the form of this file. */
const swapped = (text: string, n: Numbers) =>
  text.replace(/\d[\d,]*(?:\.\d+)?|\.\d+/g, (part) => part.replace(/[.,]/g, (c) => (c === '.' ? n.decimal : n.group)));
function day(text: string, form: Numbers['dates']) {
  return text.replace(/^(\d{4})-(\d{2})-(\d{2})(?!\d)/, (_, y: string, m: string, d: string) => {
    if (form === 'ymd') return `${y}-${m}-${d}`;
    return form === 'm/d/y' ? `${m}/${d}/${y}` : [d, m, y].join(form === 'd.m.y' ? '.' : '/');
  });
}
/** The text of a cell in the form of this file. Texts stay as they are. */
export function showCell(text: string, kind: string | undefined, n: Numbers) {
  if (isUsual(n)) return text;
  // A day with a part of it can come as a number of days.
  if (kind === 'number' || (kind === 'date' && isPlain(text))) return swapped(text, n);
  return kind === 'date' ? day(text, n.dates) : text;
}
/** A number as the workbook keeps it, which has no signs between thousands. */
const isPlain = (text: string) => /^-?\d+(?:\.\d+)?$/.test(text);
/** What is looked for, from the form of this file to the one of the workbook and back. Other texts stay. */
export const kept = (text: string, n: Numbers) => (isUsual(n) ? text : (numberIn(text, n) ?? text));
export const written = (text: string, n: Numbers) => (isPlain(text) ? showCell(text, 'number', n) : text);
export function showNumber(value: number, n: Numbers, digits = 3) {
  if (isUsual(n)) return value.toLocaleString(undefined, { maximumFractionDigits: digits });
  return swapped(value.toLocaleString('en-US', { maximumFractionDigits: digits }), n);
}
/** A number and a day in this form. */
export const sample = (n: Numbers) => `${showCell('1,234.56', 'number', n)} · ${showCell('2024-03-15', 'date', n)}`;
/** A block for the worker, which reads every number with a decimal point. A cell it would take for something else stops
 * the whole block. */
export function plainBlock(lines: string[][], formulas: boolean, n: Numbers) {
  const plain = (value: string) => {
    if (formulas && value.startsWith('=')) return value;
    const meant = readTyped(value, false, n),
      text = meant.value ?? '';
    if (typed(text, false).kind !== meant.kind)
      throw Error(`“${value.slice(0, 40)}” would become a number here. Paste it into cells that are already in the sheet.`);
    return text;
  };
  return block(lines.map((line) => line.map(plain)));
}
