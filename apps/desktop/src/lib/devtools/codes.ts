/** Pure offline helpers for QR & Barcodes: extended QR payloads, EAN-13 check digit helper, print sizing, and batch CSV/JSON validation. */
import { validateEan13, computeEan13CheckDigit } from '@/lib/devtools';
import { readJson } from '@/lib/exact_json';

export function buildEmailQrPayload(to: string, subject: string, body: string): string {
  const params: string[] = [];
  if (subject.trim()) params.push(`subject=${encodeURIComponent(subject.trim())}`);
  if (body.trim()) params.push(`body=${encodeURIComponent(body.trim())}`);
  return `mailto:${encodeURIComponent(to.trim()).replace(/%40/g, '@')}${params.length ? '?' + params.join('&') : ''}`;
}

export function buildPhoneQrPayload(phone: string): string {
  const clean = phone.trim().replace(/[^0-9+*#()\- ]/g, '');
  return clean ? `tel:${clean}` : '';
}

export function buildSmsQrPayload(phone: string, message: string): string {
  const clean = phone.trim().replace(/[^0-9+*#()\- ]/g, '');
  if (!clean) return '';
  return message.trim() ? `SMSTO:${clean}:${message.trim()}` : `SMSTO:${clean}`;
}

function escapeIcsText(text: string): string {
  return text
    .replace(/\\/g, '\\\\')
    .replace(/\r?\n/g, '\\n')
    .replace(/([;,])/g, '\\$1');
}

function toIcsUtc(isoOrLocal: string): string {
  const ms = Date.parse(isoOrLocal);
  if (!Number.isFinite(ms)) return '';
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getUTCFullYear()}${pad(d.getUTCMonth() + 1)}${pad(d.getUTCDate())}T${pad(d.getUTCHours())}${pad(d.getUTCMinutes())}${pad(d.getUTCSeconds())}Z`;
}

export function buildCalendarQrPayload(fields: { summary: string; start: string; end?: string; location?: string }): string {
  if (!fields.summary.trim() || !fields.start.trim()) return '';
  const startUtc = toIcsUtc(fields.start);
  if (!startUtc) return '';
  const endUtc = fields.end?.trim() ? toIcsUtc(fields.end) : '';
  const lines = ['BEGIN:VEVENT', `SUMMARY:${escapeIcsText(fields.summary.trim())}`, `DTSTART:${startUtc}`];
  if (endUtc) lines.push(`DTEND:${endUtc}`);
  if (fields.location?.trim()) lines.push(`LOCATION:${escapeIcsText(fields.location.trim())}`);
  lines.push('END:VEVENT');
  return lines.join('\n');
}

/** Suggests the complete 13-digit EAN-13 string when given 12 digits. */
export function calculateMissingEan13Digit(twelveDigits: string): string | null {
  const digit = computeEan13CheckDigit(twelveDigits);
  if (digit === null) return null;
  return `${twelveDigits.replace(/[\s-]/g, '')}${digit}`;
}

export interface PrintDimensions {
  moduleScalePx: number;
  targetPixels: number;
  achievedWidthMm: number;
}

export function computePrintDimensions(targetWidthMm: number, dpi: number, moduleCount: number): PrintDimensions {
  const safeMm = Math.max(10, Math.min(300, Number.isFinite(targetWidthMm) ? targetWidthMm : 40));
  const safeDpi = Math.max(72, Math.min(1200, Number.isFinite(dpi) ? dpi : 300));
  const safeModules = Math.max(21, moduleCount);
  const targetPixels = Math.round((safeMm / 25.4) * safeDpi);
  const moduleScalePx = Math.max(1, Math.floor(targetPixels / safeModules));
  const actualPixels = moduleScalePx * safeModules;
  const achievedWidthMm = Number(((actualPixels / safeDpi) * 25.4).toFixed(2));
  return { moduleScalePx, targetPixels: actualPixels, achievedWidthMm };
}

/* ─────────────────────────── Batch import & sheet capacity ─────────────────────────── */

export type BatchSymbology = 'qr' | 'ean13' | 'code128' | 'code39';

export function code39Error(payload: string): string | null {
  if (payload.length > 40) return 'Code 39 accepts up to 40 characters.';
  if (!payload.trim()) return 'Enter a Code 39 value.';
  if (/[^A-Z0-9 .$\/+%\-]/.test(payload)) return 'Code 39 accepts A–Z, digits, spaces and - . $ / + % only.';
  return null;
}

interface BatchRecord {
  row: number;
  payload: string;
  label: string;
  copies: number;
}

interface SourceRecord extends BatchRecord {
  lostZeroWarning?: boolean;
  fieldError?: string;
}

export interface BatchRowValidation extends BatchRecord {
  fileName: string;
  repeatOf: number | null;
  valid: boolean;
  error: string | null;
  warning: string | null;
}

export interface BatchValidationSummary {
  rows: BatchRowValidation[];
  validCount: number;
  invalidCount: number;
  repeatedCount: number;
  totalLabels: number;
  duplicateNames: number;
}

export interface BatchMapping {
  payload: string;
  label: string;
  copies: string;
}

function mappingError(columns: string[], mapping: BatchMapping) {
  if (
    columns.length > 128 ||
    columns.some((c) => !c.trim() || c.length > 128) ||
    new Set(columns.map((c) => c.trim().replace(/\s+/g, ' '))).size !== columns.length
  )
    return { ok: false as const, error: 'Use up to 128 unique column names, each 1–128 characters.' };
  if (!mapping.payload) return { ok: false as const, columns, error: 'Choose the column with the values to encode.' };
  for (const [role, name] of Object.entries(mapping)) {
    if (name && !columns.includes(name))
      return { ok: false as const, columns, error: `The ${role} column is missing. Choose another column.` };
  }
  return null;
}

export function parseBatchInput(
  raw: string,
  symbology: BatchSymbology,
  maxRows = 500,
  mapping?: BatchMapping,
):
  | { ok: true; summary: BatchValidationSummary; truncated: boolean; columns: string[]; headerless?: boolean }
  | { ok: false; error: string; columns?: string[] } {
  if (raw.length > 2_000_000) return { ok: false, error: 'Use a batch up to 2 million characters.' };
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false, error: 'Paste or import a CSV table or JSON records array.' };

  const records: SourceRecord[] = [];
  const valueFields = ['payload', 'code', 'value'];
  if (trimmed.startsWith('[')) {
    const parsed = readJson(trimmed);
    if (!parsed.ok || parsed.root.kind !== 'array') return { ok: false, error: 'Expected a valid JSON array of records.' };
    if (parsed.repeated.length) return { ok: false, error: 'Use unique JSON field names in each record.' };
    const rows = parsed.root.items.slice(0, maxRows).map((item) => new Map(item.kind === 'object' ? item.entries : []));
    const columns = mapping ? [...new Set(rows.flatMap((row) => [...row.keys()]))] : [];
    const error = mapping && mappingError(columns, mapping);
    if (error) return error;
    const sources = mapping ? [mapping.payload] : valueFields.filter((key) => rows.some((row) => row.has(key)));
    if (sources.length !== 1) return { ok: false, error: 'Use Map columns to choose one JSON field for the values to encode.' };
    for (const [i, item] of rows.entries()) {
      const rawVal = item.get(sources[0]!);
      const label = item.get(mapping?.label ?? 'label');
      const copies = item.get(mapping?.copies ?? 'copies');
      const lostZeroWarning = rawVal?.kind === 'number';
      if (lostZeroWarning && (!/^-?\d+$/.test(rawVal.text) || !Number.isSafeInteger(Number(rawVal.text))))
        return {
          ok: false,
          columns,
          error: 'Use a quoted string for the identifier on row ' + (i + 1) + ' to preserve every digit.',
        };
      let fieldError: string | undefined;
      if (parsed.root.items[i]!.kind !== 'object') fieldError = 'Use a JSON object for this row.';
      else if (rawVal && !['null', 'string', 'number'].includes(rawVal.kind))
        fieldError = 'Use text or a whole number for the payload.';
      else if (label && label.kind !== 'null' && label.kind !== 'string') fieldError = 'Use text for the label.';
      records.push({
        row: i + 1,
        payload: rawVal?.kind === 'string' ? rawVal.value : lostZeroWarning ? rawVal.text : '',
        label: label?.kind === 'string' ? label.value : '',
        copies: !copies ? 1 : copies.kind === 'number' && /^\d+$/.test(copies.text) ? Number(copies.text) : 0,
        lostZeroWarning,
        fieldError,
      });
    }
    const truncated = parsed.root.items.length > maxRows;
    return { ok: true, columns, summary: validateBatchRecords(records, symbology), truncated };
  }

  // A quoted delimiter must never silently shorten the value encoded in a label.
  const splitRow = (line: string) => {
    const fields: string[] = [];
    const field = /,(?:[ \t]*"((?:[^"]|"")*)"[ \t]*|([^",]*))(?=,|$)/y;
    const source = ',' + line;
    let offset = 0;
    do {
      if (fields.length >= 128) return null;
      field.lastIndex = offset;
      const match = field.exec(source);
      if (!match) return null;
      // Spaces are data in Code 39, even at the edges of an unquoted field.
      fields.push(match[1] !== undefined ? match[1].replace(/""/g, '"') : symbology === 'code39' ? match[2]! : match[2]!.trim());
      if (field.lastIndex === source.length) break;
      if (field.lastIndex === offset) return null;
      offset = field.lastIndex;
    } while (offset < source.length);
    return fields;
  };
  // Keep the original line numbers, including blank lines, without indexing the rest of a long file.
  const lines: { cols: string[]; number: number }[] = [];
  let number = 0;
  let more = false;
  for (const [line] of raw.matchAll(/[^\r\n]*(?:\r\n|[\r\n]|$)/g)) {
    number++;
    if (!line.trim()) continue;
    if (lines.length >= maxRows + 1) {
      more = true;
      break;
    }
    const record = symbology === 'code39' ? line.replace(/[\r\n]+$/, '') : line.trim();
    const cols = splitRow(number === 1 ? record.replace(/^\ufeff/, '') : record);
    if (!cols)
      return { ok: false, error: `Check CSV row ${number}. Use matching quotes, one line per record and at most 128 columns.` };
    lines.push({ cols, number });
  }
  const headers = lines[0]!.cols.map((c) => c.trim());
  const columns = mapping ? headers : [];
  const error = mapping && mappingError(columns, mapping);
  if (error) return error;
  const firstCols = headers.map((c) => c.toLowerCase());
  const contentColumns = firstCols.filter((c) => valueFields.includes(c));
  const hasHeader = !!mapping || contentColumns.length > 0 || firstCols.some((c) => ['label', 'filename', 'copies'].includes(c));
  if (!mapping && hasHeader && (contentColumns.length !== 1 || new Set(firstCols).size !== firstCols.length)) {
    return { ok: false, error: 'Use unique headers and Map columns to choose one column for the values to encode.' };
  }
  const payloadIdx = mapping ? columns.indexOf(mapping.payload) : hasHeader ? firstCols.indexOf(contentColumns[0]!) : 0;
  const labelIdx = mapping ? columns.indexOf(mapping.label) : hasHeader ? firstCols.indexOf('label') : 1;
  const copiesIdx = mapping ? columns.indexOf(mapping.copies) : hasHeader ? firstCols.indexOf('copies') : 3;

  const dataLines = hasHeader ? lines.slice(1) : lines;
  const truncated = more || dataLines.length > maxRows;
  for (const { number, cols } of dataLines.slice(0, maxRows)) {
    if (mapping && cols.length !== columns.length)
      return {
        ok: false,
        columns,
        error: `Check CSV row ${number}. Expected ${columns.length} columns but found ${cols.length}.`,
      };
    const count = symbology === 'code39' ? cols[copiesIdx]?.trim() : cols[copiesIdx];
    records.push({
      row: number,
      payload: cols[payloadIdx] ?? '',
      label: labelIdx >= 0 ? (cols[labelIdx] ?? '') : '',
      copies: !count ? 1 : /^\d+$/.test(count) ? Number(count) : 0,
    });
  }

  return { ok: true, columns, summary: validateBatchRecords(records, symbology), truncated, headerless: !hasHeader };
}

function validateBatchRecords(records: SourceRecord[], symbology: BatchSymbology): BatchValidationSummary {
  const firstRows = new Map<string, number>();
  let repeatedCount = 0;
  let validCount = 0;
  let invalidCount = 0;
  let totalLabels = 0;

  const rows: BatchRowValidation[] = records.map((rec) => {
    let payload = rec.payload;
    let error: string | null = null;
    if (rec.fieldError) {
      error = rec.fieldError;
    } else if (!Number.isInteger(rec.copies) || rec.copies < 1 || rec.copies > 100) {
      error = 'Copies must be a whole number from 1 to 100.';
    } else if (!payload.trim()) {
      error = 'Empty payload.';
    } else if (/\p{Surrogate}/u.test(payload) || /\p{Surrogate}/u.test(rec.label)) {
      error = 'Replace the incomplete character in the payload or label.';
    } else if (rec.label.length > 256 || Array.from(rec.label).length > 128 || /[\x00-\x1f\x7f-\x9f]/.test(rec.label)) {
      error = 'Use a single-line label up to 128 characters.';
    } else if (symbology === 'qr' && new TextEncoder().encode(payload).length > 4096) {
      error = 'QR payload exceeds 4,096 bytes.';
    } else if (symbology === 'ean13' && payload.trimStart().startsWith('-')) {
      error = 'EAN-13 cannot be a negative number.';
    } else if (symbology === 'ean13') {
      const check = validateEan13(payload);
      if (check.valid) payload = check.digits;
      else error = check.error ?? 'Invalid EAN-13 code.';
    } else if (symbology === 'code39') {
      error = code39Error(payload);
    } else if (symbology === 'code128') {
      if (payload.length > 80) {
        error = 'Code 128 exceeds 80 characters.';
      } else if (!/^[\x20-\x7e]+$/.test(payload)) {
        error = 'Code 128 supports printable ASCII characters only.';
      }
    }

    const valid = !error;
    let repeatOf: number | null = null;
    if (valid) {
      repeatOf = firstRows.get(payload) ?? null;
      if (repeatOf !== null) repeatedCount++;
      else firstRows.set(payload, rec.row);
      validCount += 1;
      totalLabels += rec.copies;
    } else {
      invalidCount += 1;
    }

    return {
      row: rec.row,
      payload,
      label: rec.label,
      fileName: `row-${String(rec.row).padStart(4, '0')}-copy-001`,
      copies: rec.copies,
      repeatOf,
      valid,
      error,
      warning: rec.lostZeroWarning ? 'JSON numeric value may have dropped leading zeros. Use a string instead.' : null,
    };
  });

  const duplicateNames = rows.length - new Set(rows.map((r) => r.fileName)).size;
  return { rows, validCount, invalidCount, repeatedCount, totalLabels, duplicateNames };
}

export interface SheetLayoutResult {
  perPage: number;
  pageCount: number;
  cellWidthMm: number;
  cellHeightMm: number;
  fits: boolean;
  reason: string | null;
}

export function calculateSheetCapacity(params: {
  pageWidthMm: number;
  pageHeightMm: number;
  marginMm: number;
  gapMm: number;
  columns: number;
  rows: number;
  totalLabels: number;
  startSlot?: number;
}): SheetLayoutResult {
  const { columns: cols, rows, marginMm, gapMm, pageHeightMm, pageWidthMm, startSlot = 1, totalLabels } = params;
  const invalid = (reason: string) => ({ perPage: 0, pageCount: 0, cellWidthMm: 0, cellHeightMm: 0, fits: false, reason });
  if (![cols, rows].every((n) => Number.isInteger(n) && n >= 1 && n <= 50)) return invalid('Use 1 to 50 whole rows and columns.');
  if (![pageHeightMm, pageWidthMm].every((n) => Number.isFinite(n) && n >= 50 && n <= 500))
    return invalid('Use page dimensions from 50 to 500 mm.');
  if (![marginMm, gapMm].every((n) => Number.isFinite(n) && n >= 0 && n <= 250))
    return invalid('Use margins and gaps from 0 to 250 mm.');
  if (!Number.isInteger(startSlot) || startSlot < 1 || startSlot > cols * rows)
    return invalid('Choose a first position inside the sheet.');
  if (!Number.isInteger(totalLabels) || totalLabels < 0 || totalLabels > 5000)
    return invalid('Use at most 5,000 labels per PDF.');
  const perPage = cols * rows;
  const usableW = params.pageWidthMm - params.marginMm * 2 - params.gapMm * (cols - 1);
  const usableH = params.pageHeightMm - params.marginMm * 2 - params.gapMm * (rows - 1);
  const cellWidthMm = usableW / cols;
  const cellHeightMm = usableH / rows;
  if (cellWidthMm < 10 || cellHeightMm < 10) {
    return {
      perPage,
      pageCount: 0,
      cellWidthMm: Number(cellWidthMm.toFixed(1)),
      cellHeightMm: Number(cellHeightMm.toFixed(1)),
      fits: false,
      reason: 'Cells are smaller than 10 mm. Reduce rows, columns, margins, or gaps.',
    };
  }
  const offset = Math.max(0, Math.min(perPage - 1, Math.floor((params.startSlot ?? 1) - 1)));
  const pageCount = params.totalLabels > 0 ? Math.ceil((params.totalLabels + offset) / perPage) : 0;
  if (pageCount > 250) return invalid('Use at most 250 pages per PDF.');
  return {
    perPage,
    pageCount,
    cellWidthMm: Number(cellWidthMm.toFixed(1)),
    cellHeightMm: Number(cellHeightMm.toFixed(1)),
    fits: true,
    reason: null,
  };
}
