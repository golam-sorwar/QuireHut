import { formatRowLocations, type MatchStatus, type ReconcileEntry } from './data';

export const credentialValue =
  /\bbearer\s+\S|\bbasic\s+[a-z0-9+/]{8,}|(?:password|passwd|passphrase|secret|token|authorization|cookie|api[ _-]?key|private[ _-]?key)["']?\s*[:=]\s*\S|-----BEGIN [A-Z ]*PRIVATE KEY-----/i;
export const credentialField =
  /password|passwd|passphrase|secret|token|authorization|cookie|api[ _-]?key|private[ _-]?key|bearer\s/i;

export function sourceLabel(name: string, fallback: string) {
  return name.length > 1024 || /[\\/\p{Cc}\p{Cf}]/u.test(name) || credentialValue.test(name) ? fallback : name;
}

const status: Record<Exclude<MatchStatus, 'matched'>, string> = {
  changed: 'Changed',
  'left-only': 'Only in the first table',
  'right-only': 'Only in the second table',
  ambiguous: 'Needs your decision',
  invalid: 'Invalid',
};
const maxText = 128 * 1024;
const large = { problem: 'This copy is too large. Filter to 100 exceptions or fewer, or save the CSV exceptions instead.' };
export const privateComparison = { problem: 'This comparison may contain credentials. Send the summary only.' };

/** Only copy what the review identifies as an exception. Never expand a whole row, a decision note or a suggested pair. */
export function comparisonNote(entries: ReconcileEntry[], names: { left: string; right: string }, locationsOnly: boolean) {
  const lines: string[] = [];
  let count = 0;
  let fields = 0;
  let length = 0;
  for (const entry of entries) {
    if (entry.status === 'matched') continue;
    fields += entry.leftRows.length + entry.rightRows.length + entry.keyValues.length + entry.diffs.length;
    if (++count > 100 || fields > 1000) return large;
    for (const row of [...entry.leftRows, ...entry.rightRows]) {
      length += row.sheet?.length ?? 0;
      if (length > maxText) return large;
      if (row.sheet && sourceLabel(row.sheet, '') !== row.sheet) return privateComparison;
    }
    const rows = formatRowLocations(entry.leftRows, entry.rightRows, { left: 'First', right: 'Second' });
    const parts = [status[entry.status], rows];
    if (entry.decision?.action === 'ignore') parts.push('Ignored');
    if (!locationsOnly) {
      const keys: string[] = [];
      for (const key of entry.keyValues) {
        length += key.length;
        if (length > maxText) return large;
        if (credentialValue.test(key)) return privateComparison;
        keys.push(JSON.stringify(key));
      }
      if (keys.length) parts.push('Identifier: ' + keys.join(' / '));
      for (const { leftColumn, rightColumn, leftValue, rightValue, delta } of entry.diffs) {
        length += leftColumn.length + rightColumn.length + leftValue.length + rightValue.length + (delta?.length ?? 0);
        if (length > maxText) return large;
        if (
          credentialField.test(leftColumn) ||
          credentialField.test(rightColumn) ||
          credentialValue.test(leftValue) ||
          credentialValue.test(rightValue)
        )
          return privateComparison;
        const field = leftColumn === rightColumn ? leftColumn : `${leftColumn} → ${rightColumn}`;
        const change = `${JSON.stringify(leftValue)} → ${JSON.stringify(rightValue)}`;
        parts.push(`${JSON.stringify(field)}: ${change}${delta ? ` (delta ${delta})` : ''}`);
      }
    }
    lines.push(parts.join(' · '));
  }
  if (!count) return { problem: 'No exceptions match these filters. Choose a different status or search.' };
  const text = [
    `Comparison exceptions (${count}) · First: ${names.left} → Second: ${names.right}`,
    'Snapshot only. Use Back while the comparison is open, or compare the sources again and check these rows.',
    ...(locationsOnly ? ['Workbook visibility could not be checked. Cell values and identifiers are omitted.'] : []),
    ...lines,
  ].join('\n\n');
  return new TextEncoder().encode(text).length > maxText ? large : { text };
}
