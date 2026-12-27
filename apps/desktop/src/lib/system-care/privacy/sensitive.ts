import type { CareFolder } from '@/bindings/CareFolder';
import type { SelectionHint } from './sharing';

// Only examine labels already supplied by a user-selected folder. Do not fetch
// a file to test the guess. Never use a display label as a path or a handle.
const categories = [
  [
    'Access details',
    /\b(?:passwords?|passphrases?|recovery codes?|private key|credentials|backup codes?|seed phrase|api keys?|vault export|password export|secret keys?|otp codes?)\b/,
    'A name used for sign-in or recovery information. Keep these out of shared folders.',
  ],
  [
    'Identity',
    /\b(?:passports?|social security|birth certificates?|driver(?: s|s)? licen[cs]e|identity cards?|national id|ssn|residence permit|visa application|id scans?|identity scans?|voter id)\b/,
    'A name used for identification records. Check for document numbers, signatures and faces.',
  ],
  [
    'Finance',
    /\b(?:pay ?slips?|bank statements?|tax returns?|tax forms?|w ?2|1099|credit cards?|payroll|account statements?|bank details|salary slips?|mortgage|routing numbers?|direct deposit)\b/,
    'A name associated with money or taxes. Check for personal details and account numbers.',
  ],
  [
    'Health',
    /\b(?:medical|prescriptions?|health records?|lab results?|patient records?|blood tests?|diagnosis|insurance claims?|vaccination records?|hospital discharge)\b/,
    'The name suggests a health record. Check for names, dates and medical details.',
  ],
  [
    'Personal records',
    /\b(?:employment contracts?|offer letters?|background checks?|lease agreements?|legal notices?|school records?|marriage certificates?|divorce papers?|power of attorney)\b/,
    'The name suggests personal paperwork. Check for addresses, names and signatures.',
  ],
] as const;

export interface NameHint {
  name: string;
  category: string;
  evidence: string;
  selection?: SelectionHint;
}

// Keep natural number suffixes useful, including year and copy numbers.
function clue(name: string) {
  const stem = name.replace(/\.[a-z0-9]{1,8}$/i, '');
  const normalized = stem
    .normalize('NFKC')
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .replace(/([A-Z])([A-Z][a-z])/g, '$1 $2')
    .toLowerCase()
    .replace(/([a-z])(\d{4})/g, '$1 $2')
    .replace(/[^a-z0-9]+/g, ' ');
  if (/\.(?:kdbx|pfx|p12)$/i.test(name) || /^(?:id_rsa|id_ed25519|\.env(?:\.[\w-]+)?)$/i.test(name))
    return {
      category: 'Access details',
      evidence: 'A file type often used for credentials, certificates or secrets. Keep the original private.',
    };
  const match = categories.find(([, pattern]) => pattern.test(normalized));
  return match && { category: match[0], evidence: match[2] };
}

const limit = 100;
export function sensitiveNames(folder: CareFolder) {
  const rows = folder.rows.slice(0, limit);
  const names = new Map<string, number>();
  for (const row of rows) names.set(row.name, (names.get(row.name) ?? 0) + 1);
  const entries: NameHint[] = [];
  const other: NameHint[] = [];
  let checked = 0;
  let incomplete = false;
  for (const row of rows) {
    if (row.directory) continue;
    // The broker clamps labels at 180 characters and replaces unsafe characters.
    // Avoid a handoff for a clipped, repaired, ambiguous or unreadable name.
    if (
      row.skipped ||
      !row.name ||
      row.name.length > 360 ||
      [...row.name].length >= 180 ||
      /[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069\ufffd/\\]/u.test(row.name) ||
      names.get(row.name) !== 1
    ) {
      incomplete = true;
      continue;
    }
    checked++;
    const kind = /\.pdf$/i.test(row.name) ? 'PDF' : /\.(?:jpe?g|png|tiff?|webp)$/i.test(row.name) ? 'Photo' : null;
    const selection: SelectionHint | undefined =
      kind && Number.isSafeInteger(row.logical) && row.logical > 0 ? { name: row.name, bytes: row.logical, kind } : undefined;
    const hint = clue(row.name);
    if (hint) entries.push({ name: row.name, ...hint, selection });
    else if (selection)
      other.push({
        name: row.name,
        category: selection.kind,
        selection,
        evidence: 'File type only. The name gives no specific privacy clue.',
      });
  }
  return {
    entries,
    other,
    checked,
    partial: !!(
      incomplete ||
      folder.rows.length > limit ||
      folder.truncated ||
      folder.scanLimited ||
      folder.skipped ||
      folder.linked ||
      folder.omitted ||
      checked < folder.files
    ),
  };
}
