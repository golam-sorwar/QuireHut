export interface SheetTab {
  /** The name to show, after any change that is not saved yet. */
  name: string;
  hidden: boolean;
  /** The name in the file. A sheet that exists only in the unsaved changes has none. */
  source?: string;
  removed?: boolean;
}
export interface SheetStep {
  op: string;
  name?: string;
  at?: number;
}
/** The sheets as they will be saved. The worker shows one sheet at a time, so changes made on the others are added here. */
export function sheetTabs(
  sheets: readonly { name: string; hidden?: boolean }[],
  changes: ReadonlyMap<string, readonly SheetStep[]>,
) {
  const tabs: SheetTab[] = sheets.map((s) => ({ name: s.name, hidden: !!s.hidden, source: s.name }));
  for (const [source, steps] of changes)
    for (const step of steps) {
      const own = tabs.find((t) => t.source === source);
      const named = step.name ? tabs.find((t) => t.name === step.name) : own;
      if ((step.op === 'addSheet' || step.op === 'copySheet') && step.name) tabs.push({ name: step.name, hidden: false });
      else if (step.op === 'renameSheet' && own && step.name) own.name = step.name;
      else if (step.op === 'deleteSheet' && own) own.removed = true;
      else if (step.op === 'hideSheet' && named) named.hidden = true;
      else if (step.op === 'showSheet' && named) named.hidden = false;
      else if (step.op === 'moveSheet' && own && step.at) {
        tabs.splice(tabs.indexOf(own), 1);
        tabs.splice(step.at - 1, 0, own);
      }
    }
  return tabs;
}
/** A name that is still free, such as "Sheet3" or "Sales copy". */
export function freeName(base: string, taken: readonly string[]): string {
  const used = new Set(taken.map((n) => n.toLowerCase()));
  for (let n = 1; ; n++) {
    const end = base === 'Sheet' ? String(n) : n > 1 ? ' ' + n : '';
    const name = base.slice(0, 31 - end.length) + end;
    if (!used.has(name.toLowerCase())) return name;
  }
}
