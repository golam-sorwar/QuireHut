/** What can be worth a look in a column, with the row of the file where it is first. */
export type Finding = 'errors' | 'doubtful' | 'blankResult' | 'empty' | 'typed' | 'spaces' | 'codes' | 'textNumbers' | 'repeats';
export interface ColumnReport {
  column: number;
  name: string;
  hidden: boolean;
  /** Cells with a value that counts. Errors count too. */
  filled: number;
  distinct: number;
  formulas: number;
  numbers: number;
  text: number;
  dates: number;
  booleans: number;
  min: number | null;
  max: number | null;
  average: number | null;
  found: Partial<Record<Finding, { row: number; count: number }>>;
}
interface Place {
  sheet: number;
  column: number;
  row: number;
}
export interface AuditPage {
  /** The name in the file, and the one that is shown. */
  sheet: string;
  name: string;
  hidden: boolean;
  index: number;
  sheets: number;
  unread?: boolean;
  rows?: number;
  columns?: number;
  checkedColumns?: number;
  hiddenRows?: number;
  heading?: number;
  protected?: boolean;
  done?: ColumnReport[];
  next: Place | null;
}
export interface SheetReport {
  sheet: string;
  name: string;
  hidden: boolean;
  unread: boolean;
  rows: number;
  columns: number;
  /** Fewer than all in a sheet that is too large to check whole. */
  checkedColumns: number;
  hiddenRows: number;
  heading: number;
  protected: boolean;
  done: ColumnReport[];
}
export type AskAudit = (audit: Place) => Promise<AuditPage | undefined>;

/**
 * Reads every sheet in short steps, with its hidden rows and columns. What is done so far is told after each step.
 * The answer false stops the check.
 */
export async function audit(ask: AskAudit, progress: (reports: SheetReport[], sheets: number, row: number) => boolean) {
  const reports: SheetReport[] = [];
  for (let at: Place | null = { sheet: 0, column: 0, row: 0 }; at;) {
    const page: AuditPage | undefined = await ask(at);
    const next: Place | null = page?.next ?? null;
    // A step that leads nowhere would never end.
    const further =
      !next ||
      next.sheet === at.sheet + 1 ||
      (next.sheet === at.sheet && (next.column > at.column || (next.column === at.column && next.row > at.row)));
    if (page && further) {
      let own = reports[page.index];
      if (!own)
        reports[page.index] = own = {
          sheet: page.sheet,
          name: page.name,
          hidden: page.hidden,
          unread: !!page.unread,
          rows: page.rows ?? 0,
          columns: page.columns ?? 0,
          checkedColumns: page.checkedColumns ?? 0,
          hiddenRows: page.hiddenRows ?? 0,
          heading: page.heading ?? 0,
          protected: !!page.protected,
          done: [],
        };
      own.done.push(...(page.done ?? []));
    }
    if (!progress([...reports], page?.sheets ?? 0, next?.row ?? 0)) return;
    if (!page || !further) throw Error('The workbook changed. Check it again.');
    at = next;
  }
  return reports;
}

/** The columns to look at first are those with a finding. */
export const worth = (c: ColumnReport) => Object.keys(c.found).length > 0 || (c.text > 0 && c.numbers > 0);
