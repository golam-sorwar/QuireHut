import type { OpenedFile } from '@/bindings/OpenedFile';
import type { SheetContent } from '@/bindings/SheetContent';
import type { WorkbookSummary } from '@/bindings/WorkbookSummary';
import { AppError, asError, call } from '@/lib/bridge';
import { defaultImportOptions, type DataTable, type DataImportOptions } from '@/lib/data';
import { explain } from '@/lib/format';
import type { Edit } from './edit';
import { readTyped, type Numbers } from './numbers';
import { plainSheet } from './view';

export const numberForms = {
  point: { label: '1,234.56', decimal: '.', group: ',' },
  comma: { label: '1.234,56', decimal: ',', group: '.' },
  spaceComma: { label: '1 234,56', decimal: ',', group: ' ' },
  spacePoint: { label: '1 234.56', decimal: '.', group: ' ' },
  apostrophe: { label: "1'234.56", decimal: '.', group: "'" },
  plainPoint: { label: '1234.56', decimal: '.', group: '' },
  plainComma: { label: '1234,56', decimal: ',', group: '' },
} as const;
export type FileReading = 'keep' | keyof typeof numberForms;
export type ColumnReading = FileReading | 'text' | 'dmy' | 'mdy' | 'ymd';
const dateOrder = { dmy: 'd/m/y', mdy: 'm/d/y', ymd: 'ymd' } as const;

function readValue(raw: string, as: Exclude<ColumnReading, 'keep'>) {
  if (as === 'text' || raw.length > 40) return;
  if (as === 'dmy' || as === 'mdy' || as === 'ymd') {
    if (!/^\d{1,4}([./-])\d{1,2}\1\d{1,4}$/.test(raw)) return;
    const read = readTyped(raw, true, { decimal: '.', group: '', dates: dateOrder[as] });
    if (read.kind === 'date' && read.value! >= '1900-01-01') return read;
    return;
  }
  // The clipboard reader never runs formulas. A non-default form also checks the grouping of 1,234.56.
  const form: Numbers = { ...numberForms[as], dates: 'd/m/y' };
  if (!/^-?[\d., '\u00a0\u202f]+$/.test(raw)) return;
  const read = readTyped(raw, false, form);
  if (read.kind === 'number' && !/^-0(?:\.0+)?$/.test(read.value!)) return read;
}

/** Read only original, populated cells. The checked edits use source addresses even after sorting or filtering. */
export function readingPreview(sheet: SheetContent, file: FileReading, columns: Record<number, ColumnReading>) {
  const changes: { before: string; kind: string; edit: Edit }[] = [];
  const examples: { row: number; column: number; raw: string }[] = [];
  let kept = 0;
  const headings = sheet.rows.find((r) => r.row === sheet.heading)?.cells ?? [];
  const names = new Set(
    headings
      .filter((c) => /(?:^|[^a-z0-9])(?:ids?|identifiers?|versions?|codes?)(?:$|[^a-z0-9])/i.test(c.raw))
      .map((c) => c.column),
  );
  for (const { row, cells } of sheet.rows) {
    if (row <= sheet.heading) continue;
    for (const { column, raw, kind, formula } of cells) {
      if (!raw || formula !== null) continue;
      const choice = columns[column] ?? (names.has(column) || kind === 'date' || kind === 'boolean' ? 'keep' : file);
      if (choice === 'keep') continue;
      const read = readValue(raw, choice);
      if (!read && choice !== 'text') {
        if (columns[column] || /^-?\d/.test(raw)) {
          kept++;
          if (examples.length < 5) examples.push({ row, column, raw });
        }
        if (!columns[column]) continue;
      }
      const edit: Edit = { row, column, ...(read ?? { kind: 'text', value: raw }) };
      // Inferred dates in a delimited file are still text until the writer receives a date edit.
      if (edit.kind !== 'date' && kind === edit.kind && raw === edit.value) continue;
      if (changes.length === 10_000) return { changes, kept, examples, overflow: true };
      changes.push({ before: raw, kind, edit });
    }
  }
  return { changes, kept, examples, overflow: false };
}

/** The reading exceptions of one open file, until it is closed. Keyed by its handle. */
const recorded = new Map<string, { file: FileReading; columns: Record<number, ColumnReading>; heads: string[]; at: number }>();

/** A fresh read keeps the recorded exceptions where every column is still the same one. */
export function keepReading(
  handle: string | undefined,
  heads: string[],
  file: FileReading,
  columns: Record<number, ColumnReading>,
  at: number,
) {
  if (!handle) return;
  recorded.set(handle, { file, columns: { ...columns }, heads: [...heads], at });
}

export function keptReading(handle: string | undefined, heads: string[]) {
  const saved = handle ? recorded.get(handle) : undefined;
  if (!saved || saved.heads.length !== heads.length || saved.heads.some((h, i) => h !== heads[i])) return;
  return { file: saved.file, columns: { ...saved.columns }, at: saved.at };
}

export function dropReading(handle: string | undefined) {
  if (handle) recorded.delete(handle);
}

export async function summary(file: OpenedFile, options: DataImportOptions = defaultImportOptions()) {
  if (file.error) throw file.error;
  return (await call('runTool', { kind: 'sheet.summary', handles: [file.handle], params: { options } })) as WorkbookSummary;
}

export async function content(file: OpenedFile, sheet: string, options: DataImportOptions) {
  try {
    const result = (await call('runTool', {
      kind: 'sheet.content',
      handles: [file.handle],
      params: { sheet, options },
    })) as SheetContent;
    return { sheet: result, table: null };
  } catch (e) {
    const error = asError(e);
    if (!('detail' in error && /open the plain table/i.test(error.detail))) throw e;
    const { heading, hiddenRows, hiddenColumns, ...table } = (await call('runTool', {
      kind: 'sheet.plain',
      handles: [file.handle],
      params: { sheet, options },
    })) as DataTable & Pick<SheetContent, 'heading' | 'hiddenRows' | 'hiddenColumns'>;
    const result = plainSheet(table, sheet, heading);
    result.hiddenRows = hiddenRows;
    result.hiddenColumns = hiddenColumns;
    result.notices.unshift(
      'This sheet is shown without formatting because the full preview was too large. Hidden rows and columns are omitted.',
    );
    return { sheet: result, table };
  }
}

/** Why a change was not made, in the words of whoever refused it. */
export function reason(e: unknown) {
  if (e instanceof AppError) return 'detail' in e.info ? e.info.detail : readFailure(e);
  return e instanceof Error ? e.message : readFailure(e);
}
export function readFailure(e: unknown) {
  const error = asError(e);
  if (
    error.code === 'memoryBudget' ||
    ('detail' in error && /too (many|large)|cell limit|exceed|5,?000,?000/i.test(error.detail))
  )
    return 'This file has more cells than QuireHut can show. Split it, or open one sheet.';
  if (error.code === 'damaged') return 'This spreadsheet is damaged or incomplete. Try another copy.';
  const message = explain(error);
  return message.title.replace(/\.$/, '') + '. ' + message.next;
}
