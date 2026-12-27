import { endsIn } from '@/lib/format';

/** Files that open as a spreadsheet. The file window offers only these. */
export const spreadsheets = ['xlsx', 'xlsm', 'ods', 'csv', 'tsv'];
/** Spreadsheets whose rows another tool can read as a list. */
export const lists = ['xlsx', 'csv', 'tsv'];
/** Files the comparison reads as a table. */
export const tables = ['xlsx', 'xlsm', 'csv', 'tsv', 'txt', 'json', 'xml', 'html', 'htm', 'md', 'markdown'];
export const isSpreadsheet = (name: string) => endsIn(name, spreadsheets);
