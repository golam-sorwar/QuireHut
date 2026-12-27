import type { CareFolder } from '@/bindings/CareFolder';

// Read only names already supplied by a user-selected folder. Do not fetch a file to test the guess.
const categories = [
  [
    'Identity',
    /(?:^|[^a-z])(?:passport|social security|birth certificate|driver s licen[cs]e|identity card|national id|ssn)(?:$|[^a-z])/,
  ],
  [
    'Finance',
    /(?:^|[^a-z])(?:pay ?slip|bank statement|tax return|tax form|w 2|w2|credit card|payroll|account statement)(?:$|[^a-z])/,
  ],
  ['Health', /(?:^|[^a-z])(?:medical|prescription|health record|lab results|patient record)(?:$|[^a-z])/],
  ['Access details', /(?:^|[^a-z])(?:passwords?|recovery codes?|private key|credentials|backup codes?)(?:$|[^a-z])/],
] as const;

export function sensitiveNames(folder: CareFolder) {
  const visible = folder.rows.filter((r) => !r.directory && !r.skipped && !!r.name);
  const entries = visible.flatMap((row) => {
    const normalized = row.name
      .slice(0, 512)
      .replace(/([a-z])([A-Z])/g, '$1 $2')
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, ' ');
    const category = categories.find(([, pattern]) => pattern.test(normalized))?.[0];
    return category ? [{ name: row.name, category }] : [];
  });
  return {
    entries,
    checked: visible.length,
    partial: !!(
      folder.truncated ||
      folder.scanLimited ||
      folder.skipped ||
      folder.linked ||
      folder.omitted ||
      visible.length < folder.files
    ),
  };
}
