import type { OpenedFile } from '@/bindings/OpenedFile';
import { readParts, readTimes } from './media';
import { problems, type Field, type Values } from './tools';

export type ProjectStudio = 'image' | 'audio' | 'video';
export interface ProjectEdits {
  data: string;
  extras: string[];
}

/** Include the displayed geometry and timebase as well as the broker's revision check. */
export function projectSource(file: OpenedFile) {
  const info = file.info;
  if (info?.type === 'image') return [info.type, info.width, info.height, info.orientation, info.frames];
  if (info?.type === 'media') {
    const { duration, width, height, fps, videoTracks, audioTracks } = info.details;
    return [info.type, width, height, duration, fps, videoTracks, audioTracks];
  }
  return null;
}

export function projectData(text: string, file: OpenedFile): string | null {
  try {
    const p = JSON.parse(text);
    const expected = projectSource(file);
    if (
      expected &&
      p &&
      typeof p.edits === 'string' &&
      Object.keys(p).length === 2 &&
      JSON.stringify(p.source) === JSON.stringify(expected)
    )
      return p.edits;
  } catch {
    /* Invalid project. */
  }
  return null;
}

/** Never restore dynamic handles, output paths, or commands. Validate hidden fields too. */
function allowed(f: Field, v: unknown) {
  switch (f.type) {
    case 'number':
      return (
        (v === null && f.optional) ||
        (typeof v === 'number' &&
          Number.isFinite(v) &&
          (f.decimal || Number.isSafeInteger(v)) &&
          v >= (f.min ?? -1e9) &&
          v <= (f.max ?? 1e9))
      );
    case 'limit':
      return v === null || (typeof v === 'number' && Number.isSafeInteger(v) && v > 0);
    case 'toggle':
      return typeof v === 'boolean' && (f.key !== 'picture' || !v);
    case 'text':
      return typeof v === 'string' && v.length <= 65536;
    case 'select':
    case 'choice':
      return f.options.some(([option]) => v === option);
    default:
      return false;
  }
}
export function readMediaProject(fields: Field[], data: string) {
  let values: Values;
  try {
    values = JSON.parse(data);
  } catch {
    return null;
  }
  if (
    !values ||
    typeof values !== 'object' ||
    Array.isArray(values) ||
    Object.keys(values).length !== fields.length ||
    !fields.every((f) => Object.hasOwn(values, f.key) && allowed(f, values[f.key]))
  )
    return null;
  if (values.markers) {
    const points = readTimes(String(values.markers));
    if (!points || points.length > 200 || points.some((t, i) => t <= 0 || (i > 0 && t <= points[i - 1]!))) return null;
  }
  const cuts = readParts(String(values.cuts ?? '')),
    silence = readParts(String(values.silences ?? ''));
  if (!cuts || !silence || cuts.length + 2 * silence.length > 200) return null;
  return Object.keys(problems(fields, values)).length ? null : values;
}

export function mediaProject(fields: Field[], values: Values): ProjectEdits | null {
  const data = JSON.stringify(Object.fromEntries(fields.map((f) => [f.key, values[f.key]])));
  return readMediaProject(fields, data) ? { data, extras: [] } : null;
}
