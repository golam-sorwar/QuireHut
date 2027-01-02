import { byteLimit, type ByteUnit } from './format';

export function requestText(text: string) {
  return text
    .toLowerCase()
    .replace(/[–—−]/g, '-')
    .replace(/[“”"’.!?]+$/g, '')
    .replace(/\bplease\b/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

const unit: Record<string, ByteUnit> = { kb: 'KB', mb: 'MB', gb: 'GB', kib: 'KiB', mib: 'MiB', gib: 'GiB' };
const sizeWords = String.raw`(?:to\s+)?(below|under|less than|smaller than|within|at most|up to|max|maximum|no more than|to)?\s*(\d[\d.,]*)\s*([kmg]i?b)\b`;
/** “below” leaves out the size itself; “at most” includes it. */
function limitOf(m: RegExpExecArray): number | undefined {
  const text = /^\d{1,3}(,\d{3})+$/.test(m[2]!) ? m[2]!.replaceAll(',', '') : m[2]!.replace(',', '.');
  const strict = /below|under|less|smaller/.test(m[1] ?? '');
  return byteLimit(Number(text), unit[m[3]!]!, strict) ?? undefined;
}
export function takeSize(t: string): { rest: string; limit?: number } | null {
  const m = new RegExp(sizeWords).exec(t);
  if (!m) return { rest: t };
  const limit = limitOf(m);
  return limit ? { rest: `${t.slice(0, m.index)} ${t.slice(m.index + m[0].length)}`.replace(/\s+/g, ' ').trim(), limit } : null;
}

/** “5 to 12, 15 and the last” as the page list every tool takes. */
export function pageList(t: string): string | null {
  const first = /^(?:the )?first ([1-9]\d*)(?: pages?)?$/.exec(t);
  if (first) return Number(first[1]) > 1 ? `1-${first[1]}` : '1';
  const one = /^(?:the )?(first|last|odd|even)(?: pages?)?$/.exec(t);
  if (one) return one[1] === 'first' ? '1' : one[1]!;
  const m = /^(?:the )?pages? (.+)$/.exec(t);
  if (!m) return null;
  const list = m[1]!
    .replace(/\s*(?:-|\bto\b|\bthrough\b|\buntil\b)\s*/g, '-')
    .replace(/\s*(?:,\s*and\b|,|\band\b)\s*/g, ',')
    .replace(/the /g, '')
    .replaceAll(',', ', ');
  return /^(?:[1-9]\d*|last|odd|even|all)(?:-(?:[1-9]\d*|last))?(?:, (?:[1-9]\d*|last|odd|even)(?:-(?:[1-9]\d*|last))?)*$/.test(
    list,
  )
    ? list
    : null;
}
