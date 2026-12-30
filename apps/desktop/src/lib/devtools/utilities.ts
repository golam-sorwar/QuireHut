/** Pure offline helpers for integers, UUIDs, timestamps and schedules. */

export const INTEGER_BASES = [
  { base: 2, name: 'Binary' },
  { base: 8, name: 'Octal' },
  { base: 10, name: 'Decimal' },
  { base: 16, name: 'Hexadecimal' },
] as const;
export type IntegerBase = (typeof INTEGER_BASES)[number]['base'];

export function convertInteger(raw: string, base: IntegerBase) {
  const tooLarge = { ok: false, error: 'Use up to 4,096 digits and a magnitude of at most 4,096 bits.' } as const;
  if (raw.length > 4100) return tooLarge;
  const text = raw.trim();
  const prefix = { 2: '0b', 8: '0o', 10: '', 16: '0x' }[base];
  let start = /^[+-]/.test(text) ? 1 : 0;
  if (text.slice(start).toLowerCase().startsWith(prefix)) start += prefix.length;
  const digits = text.slice(start);
  if (digits.length > 4096) return tooLarge;
  if (!digits) return { ok: false, error: 'Enter at least one digit.' } as const;
  const invalid = digits.search({ 2: /[^01]/, 8: /[^0-7]/, 10: /[^0-9]/, 16: /[^0-9a-f]/i }[base]);
  if (invalid >= 0)
    return {
      ok: false,
      error: `Invalid digit “${digits[invalid]}” at position ${start + invalid + 1} for base ${base}.`,
    } as const;
  const magnitude = BigInt(prefix + digits);
  if (magnitude >= 1n << 4096n) return tooLarge;
  const n = text.startsWith('-') ? -magnitude : magnitude;
  return { ok: true, values: { 2: n.toString(2), 8: n.toString(8), 10: n.toString(10), 16: n.toString(16) } } as const;
}

/* ─────────────────────────── UUID v4 & v7 ─────────────────────────── */

export type UuidVersion = 'v4' | 'v7';

function randomBytes(count: number): Uint8Array {
  const bytes = new Uint8Array(count);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < count; i += 1) bytes[i] = Math.floor(Math.random() * 256);
  }
  return bytes;
}

function bytesToUuid(bytes: Uint8Array): string {
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

/** Generates a canonical lowercase RFC 9562 UUID v4 or time-ordered UUID v7. */
export function generateUuid(version: UuidVersion = 'v4', nowMs: number = Date.now()): string {
  const bytes = randomBytes(16);
  if (version === 'v7') {
    const ts = BigInt(Math.max(0, Math.floor(nowMs)));
    bytes[0] = Number((ts >> 40n) & 0xffn);
    bytes[1] = Number((ts >> 32n) & 0xffn);
    bytes[2] = Number((ts >> 24n) & 0xffn);
    bytes[3] = Number((ts >> 16n) & 0xffn);
    bytes[4] = Number((ts >> 8n) & 0xffn);
    bytes[5] = Number(ts & 0xffn);
    bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x70; // version 7
  } else {
    bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x40; // version 4
  }
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80; // RFC 4122/9562 variant 10xx
  return bytesToUuid(bytes);
}

export function generateUuidBatch(
  version: UuidVersion,
  count: number,
  nowMs: number = Date.now(),
): { ok: true; ids: string[] } | { ok: false; error: string } {
  if (!Number.isInteger(count) || count < 1 || count > 500) {
    return { ok: false, error: 'Enter a whole count between 1 and 500.' };
  }
  const ids = Array.from({ length: count }, (_, i) => generateUuid(version, nowMs + (version === 'v7' ? 0 : i)));
  return { ok: true, ids };
}

export function validateUuidBits(uuid: string): { valid: boolean; version: number | null; variant: string | null } {
  const clean = uuid.replace(/-/g, '').toLowerCase();
  if (!/^[0-9a-f]{32}$/.test(clean)) return { valid: false, version: null, variant: null };
  const versionNibble = Number.parseInt(clean.charAt(12), 16);
  const variantNibble = Number.parseInt(clean.charAt(16), 16);
  const variant =
    (variantNibble & 0x8) === 0
      ? 'NCS'
      : (variantNibble & 0xc) === 0x8
        ? 'RFC'
        : (variantNibble & 0xe) === 0xc
          ? 'Microsoft'
          : 'Future';
  return { valid: (versionNibble === 4 || versionNibble === 7) && variant === 'RFC', version: versionNibble, variant };
}

export function formatUuidList(
  ids: readonly string[],
  options: { uppercase: boolean; hyphens: boolean; format: 'text' | 'csv' | 'json' },
): string {
  const formatted = ids.map((id) => {
    const base = options.hyphens ? id : id.replace(/-/g, '');
    return options.uppercase ? base.toUpperCase() : base.toLowerCase();
  });
  if (options.format === 'json') return JSON.stringify(formatted, null, 2);
  if (options.format === 'csv') return ['uuid', ...formatted.map((v) => `"${v}"`)].join('\n');
  return formatted.join('\n');
}

/* ─────────────────────────── Timestamp converter ─────────────────────────── */

export type TimestampInputKind = 'auto' | 'seconds' | 'milliseconds' | 'iso' | 'local';

export const COMMON_TIMEZONES = [
  'UTC',
  'America/New_York',
  'America/Chicago',
  'America/Denver',
  'America/Los_Angeles',
  'Europe/London',
  'Europe/Paris',
  'Europe/Berlin',
  'Asia/Dhaka',
  'Asia/Kolkata',
  'Asia/Singapore',
  'Asia/Tokyo',
  'Australia/Sydney',
] as const;

export interface ZoneParts {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
  second: number;
  offsetMinutes: number;
  offsetLabel: string;
  formatted: string;
}

export function formatOffsetMinutes(minutes: number): string {
  const sign = minutes >= 0 ? '+' : '-';
  const abs = Math.abs(Math.round(minutes));
  const h = String(Math.floor(abs / 60)).padStart(2, '0');
  const m = String(abs % 60).padStart(2, '0');
  return `UTC${sign}${h}:${m}`;
}

// A schedule can make thousands of readings in the same zone. Keep just the last formatter.
let zoneFormatter: { zone: string; dtf: Intl.DateTimeFormat } | undefined;
export function getZoneParts(ms: number, timeZone: string): ZoneParts | null {
  try {
    if (zoneFormatter?.zone !== timeZone)
      zoneFormatter = {
        zone: timeZone,
        dtf: new Intl.DateTimeFormat('en-CA', {
          timeZone,
          year: 'numeric',
          month: '2-digit',
          day: '2-digit',
          hour: '2-digit',
          minute: '2-digit',
          second: '2-digit',
          hourCycle: 'h23',
        }),
      };
    const parts = zoneFormatter.dtf.formatToParts(new Date(ms));
    const map: Record<string, number> = {};
    for (const p of parts) {
      if (p.type !== 'literal') map[p.type] = Number.parseInt(p.value, 10);
    }
    const year = map.year!;
    const month = map.month!;
    const day = map.day!;
    const hour = map.hour === 24 ? 0 : map.hour!;
    const minute = map.minute!;
    const second = map.second!;
    const asUtcMs = Date.UTC(year, month - 1, day, hour, minute, second);
    const wholeSecMs = Math.floor(ms / 1000) * 1000;
    const offsetMinutes = Math.round((asUtcMs - wholeSecMs) / 60_000);
    const offsetLabel = formatOffsetMinutes(offsetMinutes);
    const formatted = `${String(year).padStart(4, '0')}-${String(month).padStart(2, '0')}-${String(day).padStart(2, '0')} ${String(hour).padStart(2, '0')}:${String(minute).padStart(2, '0')}:${String(second).padStart(2, '0')} ${offsetLabel}`;
    return { year, month, day, hour, minute, second, offsetMinutes, offsetLabel, formatted };
  } catch {
    return null;
  }
}

export type LocalTimeResolution =
  | { status: 'unique'; ms: number; offsetLabel: string }
  | { status: 'ambiguous'; candidates: { ms: number; offsetLabel: string }[] }
  | { status: 'nonexistent'; message: string };

/** Resolves a wall-clock YYYY-MM-DD HH:mm(:ss)? in an IANA timezone, detecting DST fall-back ambiguity and spring-forward gaps. */
export function resolveLocalInZone(
  year: number,
  month: number,
  day: number,
  hour: number,
  minute: number,
  second: number,
  timeZone: string,
): LocalTimeResolution {
  const targetUtc = Date.UTC(year, month - 1, day, hour, minute, second);
  const probes = [-14, -12, -10, -8, -6, -4, -2, 0, 2, 4, 6, 8, 10, 12, 14];
  const matches = new Map<number, string>();
  for (const hOff of probes) {
    const guess = targetUtc - hOff * 3_600_000;
    const p = getZoneParts(guess, timeZone);
    if (!p) continue;
    const corrected = targetUtc - p.offsetMinutes * 60_000;
    const verify = getZoneParts(corrected, timeZone);
    if (
      verify &&
      verify.year === year &&
      verify.month === month &&
      verify.day === day &&
      verify.hour === hour &&
      verify.minute === minute &&
      verify.second === second
    ) {
      matches.set(corrected, verify.offsetLabel);
    }
  }
  const sorted = Array.from(matches.entries())
    .sort((a, b) => a[0] - b[0])
    .map(([ms, offsetLabel]) => ({ ms, offsetLabel }));
  if (sorted.length === 1) return { status: 'unique', ms: sorted[0]!.ms, offsetLabel: sorted[0]!.offsetLabel };
  if (sorted.length > 1) return { status: 'ambiguous', candidates: sorted };
  return {
    status: 'nonexistent',
    message: `That local wall-clock time does not exist in ${timeZone} (skipped during a clock change).`,
  };
}

export interface TimestampConverted {
  ok: true;
  ms: number;
  usedKind: 'seconds' | 'milliseconds' | 'iso' | 'local';
  utcIso: string;
  localFormatted: string;
  zoneFormatted: string;
  zoneOffset: string;
  unixSeconds: number;
  unixMilliseconds: number;
  warnings: string[];
  candidates?: { ms: number; offsetLabel: string; utcIso: string }[];
}

export function convertTimestamp(
  raw: string,
  kind: TimestampInputKind = 'auto',
  timeZone = 'UTC',
): TimestampConverted | { ok: false; error: string } {
  const text = raw.trim();
  if (!text) return { ok: false, error: 'Enter a Unix timestamp, ISO 8601 date, or local date/time.' };

  if (kind === 'local' || (kind === 'auto' && /^\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}(?::\d{2})?$/.test(text))) {
    const m = /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?$/.exec(text);
    if (!m) return { ok: false, error: 'Use YYYY-MM-DD HH:mm or YYYY-MM-DD HH:mm:ss for local date/time.' };
    const [, ys, msStr, ds, hs, mins, ss = '0'] = m;
    const res = resolveLocalInZone(Number(ys), Number(msStr), Number(ds), Number(hs), Number(mins), Number(ss), timeZone);
    if (res.status === 'nonexistent') return { ok: false, error: res.message };
    const ms = res.status === 'unique' ? res.ms : res.candidates[0]!.ms;
    const zp = getZoneParts(ms, timeZone);
    const warnings =
      res.status === 'ambiguous'
        ? [`Ambiguous local time in ${timeZone}: matches ${res.candidates.map((c) => c.offsetLabel).join(' and ')}.`]
        : [];
    return {
      ok: true,
      ms,
      usedKind: 'local',
      utcIso: new Date(ms).toISOString(),
      localFormatted: new Date(ms).toLocaleString(),
      zoneFormatted: zp?.formatted ?? new Date(ms).toISOString(),
      zoneOffset: zp?.offsetLabel ?? 'UTC+00:00',
      unixSeconds: ms / 1000,
      unixMilliseconds: ms,
      warnings,
      ...(res.status === 'ambiguous'
        ? { candidates: res.candidates.map((c) => ({ ...c, utcIso: new Date(c.ms).toISOString() })) }
        : {}),
    };
  }

  if (kind === 'iso' || (kind === 'auto' && /^\d{4}-\d{2}-\d{2}T/.test(text))) {
    const ms = Date.parse(text);
    if (!Number.isFinite(ms)) return { ok: false, error: 'Could not parse ISO 8601 date/time.' };
    const zp = getZoneParts(ms, timeZone);
    return {
      ok: true,
      ms,
      usedKind: 'iso',
      utcIso: new Date(ms).toISOString(),
      localFormatted: new Date(ms).toLocaleString(),
      zoneFormatted: zp?.formatted ?? new Date(ms).toISOString(),
      zoneOffset: zp?.offsetLabel ?? 'UTC+00:00',
      unixSeconds: ms / 1000,
      unixMilliseconds: ms,
      warnings: [],
    };
  }

  if (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(text)) {
    return { ok: false, error: 'Enter a numeric Unix timestamp, ISO 8601 string, or YYYY-MM-DD HH:mm.' };
  }
  const num = Number(text);
  if (!Number.isFinite(num)) return { ok: false, error: 'Timestamp number is out of range.' };
  if (kind === 'auto' && Math.abs(num) >= 1e14) {
    return { ok: false, error: 'This looks like microseconds or nanoseconds. Enter seconds or milliseconds.' };
  }
  const used: 'seconds' | 'milliseconds' = kind === 'auto' ? (Math.abs(num) >= 1e11 ? 'milliseconds' : 'seconds') : kind;
  const [digits, power = '0'] = text.toLowerCase().split('e');
  const ms = used === 'seconds' ? Number(digits + 'e' + (Number(power) + 3)) : num;
  if (!Number.isFinite(ms) || Math.abs(ms) > 8.64e15) {
    return { ok: false, error: 'Timestamp is outside the valid calendar range.' };
  }
  const roundedMs = Math.round(ms);
  const warnings = !Number.isInteger(ms)
    ? ['Fractional milliseconds were rounded to the nearest millisecond for calendar display.']
    : [];
  const zp = getZoneParts(roundedMs, timeZone);
  return {
    ok: true,
    ms: roundedMs,
    usedKind: used,
    utcIso: new Date(roundedMs).toISOString(),
    localFormatted: new Date(roundedMs).toLocaleString(),
    zoneFormatted: zp?.formatted ?? new Date(roundedMs).toISOString(),
    zoneOffset: zp?.offsetLabel ?? 'UTC+00:00',
    unixSeconds: ms / 1000,
    unixMilliseconds: ms,
    warnings,
  };
}

export interface BatchTimestampRow {
  row: number;
  raw: string;
  ok: boolean;
  utcIso: string | null;
  zoneFormatted: string | null;
  error: string | null;
}

export function convertTimestampBatch(
  text: string,
  kind: TimestampInputKind,
  timeZone: string,
  maxRows = 500,
): { rows: BatchTimestampRow[]; truncated: boolean } {
  const lines = text.replace(/\r\n?/g, '\n').split('\n');
  const truncated = lines.length > maxRows;
  const rows: BatchTimestampRow[] = [];
  for (let i = 0; i < Math.min(lines.length, maxRows); i += 1) {
    const raw = lines[i]!.trim();
    if (!raw) continue;
    const res = convertTimestamp(raw, kind, timeZone);
    if (res.ok) {
      rows.push({ row: i + 1, raw, ok: true, utcIso: res.utcIso, zoneFormatted: res.zoneFormatted, error: null });
    } else {
      rows.push({ row: i + 1, raw, ok: false, utcIso: null, zoneFormatted: null, error: res.error });
    }
  }
  return { rows, truncated };
}

/* ─────────────────────────── Cron builder & next runs ─────────────────────────── */

export interface CronFieldMeta {
  label: string;
  min: number;
  max: number;
  names?: readonly string[];
  first?: number;
}

export const CRON_FIELDS: readonly CronFieldMeta[] = [
  { label: 'Minute', min: 0, max: 59 },
  { label: 'Hour', min: 0, max: 23 },
  { label: 'Day of month', min: 1, max: 31 },
  {
    label: 'Month',
    min: 1,
    max: 12,
    names: ['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'],
    first: 1,
  },
  { label: 'Day of week', min: 0, max: 7, names: ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'], first: 0 },
];

function parseCronToken(word: string, field: CronFieldMeta): number | null {
  const idx = field.names?.indexOf(word.toLowerCase()) ?? -1;
  if (idx >= 0) return idx + (field.first ?? 0);
  if (!/^\d+$/.test(word)) return null;
  const n = Number(word);
  return n >= field.min && n <= field.max ? n : null;
}

export function parseCronFieldSet(
  expr: string,
  field: CronFieldMeta,
): { ok: true; values: Set<number>; wildcard: boolean } | { ok: false; error: string } {
  const values = new Set<number>();
  const trimmed = expr.trim();
  if (!trimmed) return { ok: false, error: `${field.label} cannot be empty.` };
  const wildcard = trimmed === '*';

  for (const item of trimmed.split(',')) {
    const [range = '', stepStr, ...extra] = item.split('/');
    if (extra.length) return { ok: false, error: `${field.label} “${item}” has too many slashes.` };
    let step = 1;
    if (stepStr !== undefined) {
      if (!/^\d+$/.test(stepStr) || !Number.isSafeInteger(Number(stepStr)) || Number(stepStr) < 1) {
        return { ok: false, error: `${field.label} step “${stepStr}” must be a positive integer.` };
      }
      step = Number(stepStr);
    }
    let start: number;
    let end: number;
    if (range === '*') {
      start = field.min;
      end = field.max;
    } else if (range.includes('-')) {
      const [fromStr = '', toStr = '', ...more] = range.split('-');
      if (more.length) return { ok: false, error: `${field.label} range “${range}” is invalid.` };
      const from = parseCronToken(fromStr, field);
      const to = parseCronToken(toStr, field);
      if (from === null || to === null || from > to) {
        return { ok: false, error: `${field.label} range “${range}” must be between ${field.min} and ${field.max}.` };
      }
      start = from;
      end = to;
    } else {
      const single = parseCronToken(range, field);
      if (single === null) {
        return { ok: false, error: `${field.label} “${range}” is not valid (${field.min}–${field.max}).` };
      }
      start = single;
      end = stepStr !== undefined ? field.max : single;
    }
    for (let v = start; v <= end; v += step) {
      // Day-of-week 7 aliases Sunday (0).
      values.add(field.label === 'Day of week' && v === 7 ? 0 : v);
    }
  }
  return { ok: true, values, wildcard };
}

export interface CronOccurrence {
  ms: number;
  utcIso: string;
  formatted: string;
  offsetLabel: string;
}

/** Never let the computer's timezone choose an instant for an ambiguous clock reading. */
export function cronReference(raw: string): number {
  const text = raw.trim();
  if (!text) return Date.now();
  const iso = /^(\d{4}-\d{2}-\d{2})(?:T(?:[01]\d|2[0-3]):\d{2}(?::\d{2}(?:\.\d{1,3})?)?(?:Z|[+-]\d{2}:\d{2}))?$/;
  const date = iso.exec(text)?.[1];
  if (!date) return NaN;
  // Date.parse can carry an impossible day into the following month.
  const day = Date.parse(date);
  if (!Number.isFinite(day) || new Date(day).toISOString().slice(0, 10) !== date) return NaN;
  return Date.parse(text);
}

export function computeCronNextRuns(
  expr: string,
  fromMs: number = Date.now(),
  timeZone = 'UTC',
  count = 5,
): { ok: true; runs: CronOccurrence[]; note: string } | { ok: false; error: string } {
  if (expr.length > 512) return { ok: false, error: 'Use up to 512 characters for cron.' };
  if (!Number.isFinite(fromMs) || Math.abs(fromMs) > 8.64e15 - 730 * 86_400_000)
    return { ok: false, error: 'Enter an ISO date or add a time with Z or an offset, like 2025-11-02T01:30-05:00.' };
  if (!Number.isInteger(count) || count < 1 || count > 20) return { ok: false, error: 'Choose 1 to 20 occurrences.' };
  const parts = expr.trim().split(/\s+/).filter(Boolean);
  if (parts.length !== 5 && parts.length !== 6) {
    return { ok: false, error: 'Use 5 or 6 fields: [second] minute hour day-of-month month day-of-week.' };
  }
  const secondSet = parseCronFieldSet(parts.length === 6 ? parts.shift()! : '0', { label: 'Second', min: 0, max: 59 });
  if (!secondSet.ok) return secondSet;
  const seconds = [...secondSet.values].sort((a, b) => a - b);
  const parsed = parts.map((p, i) => parseCronFieldSet(p, CRON_FIELDS[i]!));
  for (const r of parsed) {
    if (!r.ok) return { ok: false, error: r.error };
  }
  const [minSet, hourSet, domSet, monSet, dowSet] = parsed as { ok: true; values: Set<number>; wildcard: boolean }[];
  const useOr = !domSet!.wildcard && !dowSet!.wildcard;
  let note = useOr
    ? 'Both day-of-month and day-of-week are restricted: a date matches when either matches (standard Vixie cron OR rule).'
    : 'Matches when all restricted fields match in the selected timezone. Preview only — never schedules a job.';

  function matchesDate(month: number, day: number, dow: number) {
    const domMatch = domSet!.values.has(day);
    const dowMatch = dowSet!.values.has(dow);
    return monSet!.values.has(month) && (useOr ? domMatch || dowMatch : domMatch && dowMatch);
  }

  const runs: CronOccurrence[] = [];
  const warnings = new Set<string>();
  // Visit minutes in absolute time so a repeated local hour is visited twice. Only
  // expand seconds inside a matching minute, including the current partial minute.
  let cursor = Math.floor(fromMs / 60_000) * 60_000;
  const until = cursor + 730 * 86_400_000;
  while (runs.length < count && cursor < until) {
    const zp = getZoneParts(cursor, timeZone);
    if (!zp) return { ok: false, error: `Unknown timezone “${timeZone}”.` };
    if (zp.second !== 0 || Math.abs(zp.offsetMinutes) > 1440)
      return { ok: false, error: 'This historical timezone offset is not supported. Choose a later reference date.' };
    const dow = new Date(Date.UTC(zp.year, zp.month - 1, zp.day)).getUTCDay();
    let advance = 60 - zp.minute;
    if (!matchesDate(zp.month, zp.day, dow)) {
      advance = 1440 - zp.hour * 60 - zp.minute;
    } else if (hourSet!.values.has(zp.hour)) {
      if (minSet!.values.has(zp.minute)) {
        const before = runs.length;
        for (const second of seconds) {
          const ms = cursor + second * 1000;
          if (ms <= fromMs) continue;
          const local = getZoneParts(ms, timeZone)!;
          runs.push({ ms, utcIso: new Date(ms).toISOString(), formatted: local.formatted, offsetLabel: local.offsetLabel });
          if (runs.length === count) break;
        }
        // The other occurrence may lie outside the requested preview.
        if (runs.length > before && timeZone !== 'UTC') {
          const local = resolveLocalInZone(zp.year, zp.month, zp.day, zp.hour, zp.minute, 0, timeZone);
          if (local.status === 'ambiguous') {
            const offsets = local.candidates.map((c) => c.offsetLabel).join(' and ');
            warnings.add(`${zp.formatted.slice(0, 16)} repeats with ${offsets}.`);
          }
        }
        if (runs.length === count) break;
      }
      let next = zp.minute + 1;
      while (next < 60 && !minSet!.values.has(next)) next++;
      advance = next - zp.minute;
    }

    // A change partway through an hour or day can move the next matching minute
    // inside the jump. Stop at the first minute with the new offset instead.
    let next = Math.min(until, cursor + advance * 60_000);
    const after = getZoneParts(next, timeZone);
    if (after && after.offsetMinutes !== zp.offsetMinutes) {
      let last = cursor;
      while (next - last > 60_000) {
        const mid = last + Math.floor((next - last) / 120_000) * 60_000;
        if (getZoneParts(mid, timeZone)?.offsetMinutes === zp.offsetMinutes) last = mid;
        else next = mid;
      }
      // Name the first scheduled time missing in this gap, not every clock change.
      for (let offset = zp.offsetMinutes; offset < after.offsetMinutes; offset++) {
        const missing = new Date(next + offset * 60_000 + seconds[0]! * 1000);
        if (!matchesDate(missing.getUTCMonth() + 1, missing.getUTCDate(), missing.getUTCDay())) continue;
        if (!hourSet!.values.has(missing.getUTCHours()) || !minSet!.values.has(missing.getUTCMinutes())) continue;
        warnings.add(`Skipped ${missing.toISOString().slice(0, 19).replace('T', ' ')} when the clock moved forward.`);
        break;
      }
    }
    cursor = next;
  }

  if (runs.length < count) note += ' Preview limited to 730 days.';
  if (warnings.size) note += ` Clock change: ${[...warnings].join(' ')}`;
  return { ok: true, runs, note };
}

export interface CronBuilderState {
  second?: string;
  minute: string;
  hour: string;
  dayOfMonth: string;
  month: string;
  dayOfWeek: string;
}

export function cronToBuilderState(expr: string): CronBuilderState | null {
  if (expr.length > 512) return null;
  const parts = expr.trim().split(/\s+/).filter(Boolean);
  if (parts.length !== 5 && parts.length !== 6) return null;
  const simple = /^(?:\*|\*\/\d+|\d+|\d+-\d+)$/;
  if (!parts.every((p) => simple.test(p))) return null;
  return {
    second: parts.length === 6 ? parts.shift() : undefined,
    minute: parts[0]!,
    hour: parts[1]!,
    dayOfMonth: parts[2]!,
    month: parts[3]!,
    dayOfWeek: parts[4]!,
  };
}

export function builderStateToCron(state: CronBuilderState): string {
  const prefix = state.second === undefined ? '' : `${state.second} `;
  return `${prefix}${state.minute} ${state.hour} ${state.dayOfMonth} ${state.month} ${state.dayOfWeek}`;
}
