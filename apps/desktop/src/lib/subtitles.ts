/** Subtitle cues as plain data, for the editor and for saving. */

export type CaptionCue = {
  id: number;
  start: number;
  end: number;
  text: string;
  unsure?: boolean;
};

export type CaptionStyle = 'plain' | 'box' | 'soft' | 'outline';
export type CaptionPlace = 'bottom' | 'top';
export type CaptionSize = 'small' | 'medium' | 'large';

let next = 1;
export function cueId(): number {
  return next++;
}

export function makeCue(start: number, end: number, text = '', unsure = false): CaptionCue {
  return { id: cueId(), start, end, text, unsure };
}

function clock(s: string): number | null {
  const clean = s.trim().replace(',', '.');
  const parts = clean.split(':');
  if (parts.length < 2 || parts.length > 3) return null;
  let total = 0;
  for (const part of parts) {
    const n = Number(part);
    if (!Number.isFinite(n) || n < 0) return null;
    total = total * 60 + n;
  }
  return parts.length === 2 ? total : total;
}

function pad(n: number, len = 2): string {
  return String(Math.floor(n)).padStart(len, '0');
}

export function stamp(t: number, dot = false): string {
  const ms = Math.max(0, Math.round(t * 1000));
  const sep = dot ? '.' : ',';
  return `${pad(ms / 3_600_000)}:${pad((ms / 60_000) % 60)}:${pad((ms / 1000) % 60)}${sep}${pad(ms % 1000, 3)}`;
}

export function readTimeInput(s: string): number | null {
  const v = clock(s);
  return v === null ? null : v;
}

export function formatTimeInput(t: number): string {
  const ms = Math.max(0, Math.round(t * 1000));
  const h = Math.floor(ms / 3_600_000);
  const m = Math.floor((ms / 60_000) % 60);
  const s = Math.floor((ms / 1000) % 60);
  const frac = ms % 1000;
  const base = h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
  return frac === 0 ? base : `${base}.${pad(frac, 3)}`;
}

function plainText(text: string): string {
  let out = '';
  let inside: string | null = null;
  for (const c of text) {
    if (inside === null && c === '<') {
      inside = '>';
      continue;
    }
    if (inside === null && c === '{') {
      inside = '}';
      continue;
    }
    if (inside !== null) {
      if (c === inside) inside = null;
      continue;
    }
    out += c;
  }
  return out.replace(/\\N/g, '\n').replace(/\\h/g, ' ');
}

function parseAss(text: string): CaptionCue[] {
  const cues: CaptionCue[] = [];
  for (const raw of text.replace(/\r\n/g, '\n').split('\n')) {
    const line = raw.trim();
    if (!/^Dialogue\s*:/i.test(line)) continue;
    // Dialogue: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
    const body = line.replace(/^Dialogue\s*:/i, '');
    const parts = body.split(',');
    if (parts.length < 10) continue;
    const start = clock(parts[1] ?? '');
    const end = clock(parts[2] ?? '');
    const words = parts
      .slice(9)
      .join(',')
      .replace(/\\N/g, '\n')
      .replace(/\\n/g, '\n')
      .replace(/\{[^}]*\}/g, '')
      .trim();
    if (start !== null && end !== null && end > start && words) {
      cues.push(makeCue(start, end, words));
    }
  }
  return cues;
}

export function parseCaptions(text: string): CaptionCue[] {
  const clean = text
    .replace(/^\uFEFF/, '')
    .replace(/\r\n/g, '\n')
    .trim();
  if (!clean) return [];
  if (/^\[Script Info\]/im.test(clean) || /^Dialogue\s*:/im.test(clean)) {
    const cues = parseAss(clean);
    if (cues.length) return cues;
  }
  const lines = clean.split('\n');
  const cues: CaptionCue[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i] ?? '';
    const parts = line.split('-->');
    if (parts.length >= 2) {
      const start = clock(parts[0] ?? '');
      const end = clock((parts[1] ?? '').split(/\s+/).filter(Boolean)[0] ?? '');
      i += 1;
      const words: string[] = [];
      while (i < lines.length && (lines[i] ?? '').trim() !== '') {
        words.push(lines[i] ?? '');
        i += 1;
      }
      if (start !== null && end !== null && end > start) {
        cues.push(makeCue(start, end, words.join('\n')));
      }
    } else {
      i += 1;
    }
  }
  return cues;
}

export function toSrt(cues: CaptionCue[]): string {
  return cues.map((c, i) => `${i + 1}\n${stamp(c.start)} --> ${stamp(c.end)}\n${c.text}\n`).join('\n');
}

export function toVtt(cues: CaptionCue[]): string {
  const body = cues.map((c) => `${stamp(c.start, true)} --> ${stamp(c.end, true)}\n${c.text}\n`).join('\n');
  return `WEBVTT\n\n${body}`;
}

export function sortCues(cues: CaptionCue[]): CaptionCue[] {
  return [...cues].sort((a, b) => a.start - b.start || a.end - b.end);
}

export function overlaps(cues: CaptionCue[]): boolean {
  const sorted = sortCues(cues);
  for (let i = 1; i < sorted.length; i++) {
    const prev = sorted[i - 1]!;
    const cur = sorted[i]!;
    if (cur.start < prev.end - 0.001) return true;
  }
  return false;
}

export function normalizeCues(cues: CaptionCue[]): CaptionCue[] {
  const sorted = sortCues(cues).map((c) => {
    const start = Math.max(0, c.start);
    const end = Math.max(start + 0.04, c.end);
    return { ...c, start, end };
  });
  for (let i = 1; i < sorted.length; i++) {
    const prev = sorted[i - 1]!;
    const cur = sorted[i]!;
    if (cur.start < prev.end) {
      const dur = Math.max(0.04, cur.end - cur.start);
      const start = prev.end;
      sorted[i] = { ...cur, start, end: start + dur };
    }
  }
  return sorted;
}

export function splitCue(cue: CaptionCue, at?: number): [CaptionCue, CaptionCue] | null {
  const mid = at ?? (cue.start + cue.end) / 2;
  const splitAt = Math.max(cue.start + 0.04, Math.min(cue.end - 0.04, mid));
  if (splitAt <= cue.start + 0.01 || splitAt >= cue.end - 0.01) return null;
  const text = cue.text;
  // Try to split text at a sentence or space near middle.
  let left = text;
  let right = '';
  const breakAt = text.indexOf('\n');
  if (breakAt > 0 && breakAt < text.length - 1) {
    left = text.slice(0, breakAt).trim();
    right = text.slice(breakAt + 1).trim();
  } else {
    const words = text.trim().split(/\s+/);
    if (words.length > 1) {
      const half = Math.ceil(words.length / 2);
      left = words.slice(0, half).join(' ');
      right = words.slice(half).join(' ');
    } else {
      left = text;
      right = text;
    }
  }
  return [
    { ...cue, id: cueId(), end: splitAt, text: left },
    { ...cue, id: cueId(), start: splitAt, text: right },
  ];
}

export function joinCues(a: CaptionCue, b: CaptionCue): CaptionCue {
  const start = Math.min(a.start, b.start);
  const end = Math.max(a.end, b.end);
  const text = [a.text.trim(), b.text.trim()].filter(Boolean).join('\n');
  return { id: cueId(), start, end, text, unsure: a.unsure || b.unsure };
}

export function moveCue(cue: CaptionCue, delta: number): CaptionCue {
  const dur = Math.max(0.04, cue.end - cue.start);
  const start = Math.max(0, cue.start + delta);
  return { ...cue, start, end: start + dur };
}

export function findReplace(cues: CaptionCue[], find: string, replace: string): { cues: CaptionCue[]; count: number } {
  if (!find) return { cues, count: 0 };
  let count = 0;
  const next = cues.map((c) => {
    if (!c.text.includes(find)) return c;
    const parts = c.text.split(find);
    count += parts.length - 1;
    return { ...c, text: parts.join(replace) };
  });
  return { cues: next, count };
}

export function captionFileName(name: string, ext: 'srt' | 'vtt'): string {
  const base = name.replace(/\.[^.]+$/, '') || 'subtitles';
  return `${base}.${ext}`;
}

export function downloadText(name: string, text: string): void {
  const blob = new Blob([text], { type: 'text/plain;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  URL.revokeObjectURL(url);
}

export function displayText(text: string): string {
  return plainText(text);
}
