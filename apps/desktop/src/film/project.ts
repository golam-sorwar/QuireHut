/** A simple video project: clips in order, with trims and small adjustments. */
import type { OpenedFile } from '@/bindings/OpenedFile';

export type Transition = 'none' | 'fade' | 'slide';
export type Tint = 'none' | 'warm' | 'cool' | 'mono' | 'sepia';

export type Clip = {
  id: string;
  handle: string;
  name: string;
  start: number;
  end: number | null;
  duration: number;
  volume: number;
  title: string;
  transition: Transition;
  tint: Tint;
  missing?: boolean;
};

export type FilmProject = {
  version: 1;
  id: string;
  name: string;
  clips: Clip[];
  selected: string | null;
};

export type FilmHistory = { past: FilmProject[]; present: FilmProject; future: FilmProject[] };

const LIMIT = 80;

export function makeId(): string {
  return `c-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
}

export function emptyProject(name = 'Video project'): FilmProject {
  return { version: 1, id: makeId(), name, clips: [], selected: null };
}

export function clipFromFile(file: OpenedFile): Clip {
  const info = file.info?.type === 'media' ? file.info.details : null;
  return {
    id: makeId(),
    handle: file.handle,
    name: file.name,
    start: 0,
    end: null,
    duration: info?.duration ?? 0,
    volume: 1,
    title: '',
    transition: 'none',
    tint: 'none',
  };
}

export function historyOf(project: FilmProject): FilmHistory {
  return { past: [], present: project, future: [] };
}

function same(a: FilmProject, b: FilmProject): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

export function commit(h: FilmHistory, project: FilmProject): FilmHistory {
  if (same(h.present, project)) return h;
  const past = [...h.past, h.present];
  if (past.length > LIMIT) past.shift();
  return { past, present: project, future: [] };
}

export function undo(h: FilmHistory): FilmHistory {
  const prev = h.past[h.past.length - 1];
  if (!prev) return h;
  return { past: h.past.slice(0, -1), present: prev, future: [h.present, ...h.future] };
}

export function redo(h: FilmHistory): FilmHistory {
  const next = h.future[0];
  if (!next) return h;
  return { past: [...h.past, h.present], present: next, future: h.future.slice(1) };
}

export function addFiles(project: FilmProject, files: OpenedFile[]): FilmProject {
  const clips = files.filter((f) => f.handle && !f.error).map((f) => clipFromFile(f));
  if (!clips.length) return project;
  const all = [...project.clips, ...clips];
  return { ...project, clips: all, selected: project.selected ?? all[0]?.id ?? null };
}

export function removeClip(project: FilmProject, id: string): FilmProject {
  const clips = project.clips.filter((c) => c.id !== id);
  const selected = project.selected === id ? (clips[0]?.id ?? null) : project.selected;
  return { ...project, clips, selected };
}

export function moveClip(project: FilmProject, id: string, to: number): FilmProject {
  const from = project.clips.findIndex((c) => c.id === id);
  if (from < 0) return project;
  const clips = [...project.clips];
  const [clip] = clips.splice(from, 1);
  const index = Math.max(0, Math.min(to, clips.length));
  clips.splice(index, 0, clip!);
  return { ...project, clips };
}

export function moveClipBy(project: FilmProject, id: string, step: number): FilmProject {
  const from = project.clips.findIndex((c) => c.id === id);
  if (from < 0) return project;
  return moveClip(project, id, from + step);
}

export function selectClip(project: FilmProject, id: string | null): FilmProject {
  if (project.selected === id) return project;
  return { ...project, selected: id };
}

export function updateClip(project: FilmProject, id: string, patch: Partial<Clip>): FilmProject {
  let changed = false;
  const clips = project.clips.map((c) => {
    if (c.id !== id) return c;
    changed = true;
    return { ...c, ...patch };
  });
  if (!changed) return project;
  return { ...project, clips };
}

export function markMissing(project: FilmProject, id: string, missing = true): FilmProject {
  return updateClip(project, id, { missing });
}

export function clipEnd(clip: Clip): number {
  const end = clip.end ?? clip.duration;
  if (end > 0) return Math.max(clip.start, end);
  return clip.start;
}

export function clipLength(clip: Clip): number {
  return Math.max(0, clipEnd(clip) - clip.start);
}

const KEY = 'quirehut.film.project';
const DRAFT = 'quirehut.film.draft';

export function saveProject(project: FilmProject): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(project));
    localStorage.removeItem(DRAFT);
  } catch {
    // Full storage or private mode: keep working without saving.
  }
}

export function saveDraft(project: FilmProject): void {
  try {
    localStorage.setItem(DRAFT, JSON.stringify(project));
  } catch {
    // ignore
  }
}

export function loadProject(): FilmProject | null {
  try {
    const raw = localStorage.getItem(DRAFT) ?? localStorage.getItem(KEY);
    if (!raw) return null;
    const v = JSON.parse(raw) as FilmProject;
    if (!v || v.version !== 1 || !Array.isArray(v.clips)) return null;
    return v;
  } catch {
    return null;
  }
}

export function hasDraft(): boolean {
  try {
    return localStorage.getItem(DRAFT) !== null;
  } catch {
    return false;
  }
}

export function clearSaved(): void {
  try {
    localStorage.removeItem(KEY);
    localStorage.removeItem(DRAFT);
  } catch {
    // ignore
  }
}
