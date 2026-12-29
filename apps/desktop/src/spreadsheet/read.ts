import type { OpenedFile } from '@/bindings/OpenedFile';
import type { SheetContent } from '@/bindings/SheetContent';
import type { WorkbookSummary } from '@/bindings/WorkbookSummary';
import { AppError, asError, call } from '@/lib/bridge';
import { defaultImportOptions, type DataTable, type DataImportOptions } from '@/lib/data';
import { explain } from '@/lib/format';
import { plainSheet } from './view';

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
