/** A simple video project: clips in order, with trims and small adjustments. */
import type { OpenedFile } from '@/bindings/OpenedFile';

export type Transition = 'none' | 'fade' | 'slide';
export type Tint = 'none' | 'warm' | 'cool' | 'mono' | 'sepia';
export type ClipKind = 'video' | 'audio' | 'picture' | 'title';
export type TitleStyle = 'plain' | 'bold' | 'card';
export type TitlePlace = 'center' | 'bottom' | 'top';
export type CropShape = 'none' | 'portrait' | 'square' | 'landscape' | 'portrait45';
export type FitMode = 'crop' | 'blur' | 'bars';
export type CropPosition = 'center' | 'top' | 'bottom' | 'left' | 'right';

export type Clip = {
  id: string;
  handle: string;
  name: string;
  kind: ClipKind;
  start: number;
  end: number | null;
  duration: number;
  volume: number;
  title: string;
  transition: Transition;
  tint: Tint;
  deshake?: boolean;
  missing?: boolean;
  speed?: number;
  fadeIn?: number;
  fadeOut?: number;
  duck?: boolean;
  transitionLength?: number;
  brightness?: number;
  contrast?: number;
  crop?: CropShape;
  fit?: FitMode;
  cropPosition?: CropPosition;
  titleStyle?: TitleStyle;
  titlePlace?: TitlePlace;
  titleX?: number;
  titleY?: number;
};

export type FilmProject = {
  version: 1;
  id: string;
  name: string;
  clips: Clip[];
  selected: string | null;
  transitionFor?: string | null;
};

export type FilmHistory = { past: FilmProject[]; present: FilmProject; future: FilmProject[] };

const LIMIT = 80;

export function makeId(): string {
  return `c-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
}

export function emptyProject(name = 'Video project'): FilmProject {
  return { version: 1, id: makeId(), name, clips: [], selected: null };
}

function kindOf(file: OpenedFile): ClipKind {
  const t = file.info?.type;
  if (t === 'image') return 'picture';
  if (t === 'media') {
    const d = file.info?.type === 'media' ? file.info.details : null;
    if (d && !d.videoTracks && d.audioTracks > 0) return 'audio';
  }
  return 'video';
}

export function clipFromFile(file: OpenedFile): Clip {
  const info = file.info?.type === 'media' ? file.info.details : null;
  return {
    id: makeId(),
    handle: file.handle,
    name: file.name,
    kind: kindOf(file),
    start: 0,
    end: null,
    duration: info?.duration ?? 0,
    volume: 1,
    title: '',
    transition: 'none',
    tint: 'none',
    speed: 1,
    fadeIn: 0,
    fadeOut: 0,
    duck: false,
    transitionLength: 0.5,
    brightness: 0,
    contrast: 0,
    crop: 'none',
    fit: 'crop',
    cropPosition: 'center',
    titleStyle: 'plain',
    titlePlace: 'bottom',
    titleX: 50,
    titleY: 82,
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

export function addTitle(project: FilmProject): FilmProject {
  const clip: Clip = {
    id: makeId(),
    handle: '',
    name: 'Title',
    kind: 'title',
    start: 0,
    end: 3,
    duration: 3,
    volume: 1,
    title: 'Title',
    transition: 'none',
    tint: 'none',
    speed: 1,
    fadeIn: 0,
    fadeOut: 0,
    duck: false,
    transitionLength: 0.5,
    brightness: 0,
    contrast: 0,
    crop: 'none',
    fit: 'crop',
    cropPosition: 'center',
    titleStyle: 'plain',
    titlePlace: 'center',
    titleX: 50,
    titleY: 50,
  };
  const clips = [...project.clips, clip];
  return { ...project, clips, selected: clip.id, transitionFor: null };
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
  if (project.selected === id && !project.transitionFor) return project;
  return { ...project, selected: id, transitionFor: null };
}

export function selectTransition(project: FilmProject, clipId: string): FilmProject {
  if (project.transitionFor === clipId) return { ...project, transitionFor: null };
  return { ...project, selected: clipId, transitionFor: clipId };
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

export function splitClip(project: FilmProject, id: string, at: number): FilmProject {
  const i = project.clips.findIndex((c) => c.id === id);
  if (i < 0) return project;
  const clip = project.clips[i]!;
  const len = clipLength(clip);
  if (at <= 0.05 || at >= len - 0.05) return project;
  const cut = clip.start + at;
  const left: Clip = { ...clip, end: cut };
  const right: Clip = {
    ...clip,
    id: makeId(),
    start: cut,
    end: clip.end ?? (clip.duration > 0 ? clip.duration : null),
  };
  const clips = [...project.clips];
  clips.splice(i, 1, left, right);
  return { ...project, clips, selected: right.id };
}

export function duplicateClip(project: FilmProject, id: string): FilmProject {
  const i = project.clips.findIndex((c) => c.id === id);
  if (i < 0) return project;
  const copy: Clip = { ...project.clips[i]!, id: makeId() };
  const clips = [...project.clips];
  clips.splice(i + 1, 0, copy);
  return { ...project, clips, selected: copy.id };
}

export function trimClipStart(project: FilmProject, id: string, start: number): FilmProject {
  const clip = project.clips.find((c) => c.id === id);
  if (!clip) return project;
  const end = clipEnd(clip);
  const next = Math.max(0, Math.min(start, end - 0.05));
  if (next === clip.start) return project;
  return updateClip(project, id, { start: next });
}

export function trimClipEnd(project: FilmProject, id: string, end: number): FilmProject {
  const clip = project.clips.find((c) => c.id === id);
  if (!clip) return project;
  const limit = clip.duration > 0 ? clip.duration : end;
  const next = Math.max(clip.start + 0.05, Math.min(end, limit));
  const value = clip.duration > 0 && Math.abs(next - clip.duration) < 0.01 ? null : next;
  if (value === clip.end) return project;
  return updateClip(project, id, { end: value });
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

function readKind(v: unknown): ClipKind {
  return v === 'audio' || v === 'picture' || v === 'title' || v === 'video' ? v : 'video';
}

function normClip(c: Clip): Clip {
  return {
    ...c,
    kind: readKind((c as { kind?: unknown }).kind),
    speed: typeof c.speed === 'number' && c.speed > 0 ? c.speed : 1,
    fadeIn: typeof c.fadeIn === 'number' && c.fadeIn >= 0 ? c.fadeIn : 0,
    fadeOut: typeof c.fadeOut === 'number' && c.fadeOut >= 0 ? c.fadeOut : 0,
    duck: c.duck === true,
    transitionLength: typeof c.transitionLength === 'number' && c.transitionLength >= 0 ? c.transitionLength : 0.5,
    brightness: typeof c.brightness === 'number' ? c.brightness : 0,
    contrast: typeof c.contrast === 'number' ? c.contrast : 0,
    crop: c.crop === 'portrait' || c.crop === 'square' || c.crop === 'landscape' ? c.crop : 'none',
    fit: c.fit === 'blur' || c.fit === 'bars' ? c.fit : 'crop',
    titleStyle: c.titleStyle === 'bold' || c.titleStyle === 'card' ? c.titleStyle : 'plain',
    titlePlace: c.titlePlace === 'bottom' || c.titlePlace === 'top' ? c.titlePlace : c.title ? 'bottom' : 'center',
    titleX: typeof c.titleX === 'number' ? c.titleX : 50,
    titleY: typeof c.titleY === 'number' ? c.titleY : c.title ? 82 : 50,
  };
}

export function loadProject(): FilmProject | null {
  try {
    const raw = localStorage.getItem(DRAFT) ?? localStorage.getItem(KEY);
    if (!raw) return null;
    const v = JSON.parse(raw) as FilmProject;
    if (!v || v.version !== 1 || !Array.isArray(v.clips)) return null;
    v.clips = v.clips.map((c) => normClip(c));
    v.transitionFor = typeof v.transitionFor === 'string' ? v.transitionFor : null;
    return v;
  } catch {
    return null;
  }
}

export function applyTransitionAll(project: FilmProject, transition: Transition, length: number): FilmProject {
  return { ...project, clips: project.clips.map((c) => ({ ...c, transition, transitionLength: length })) };
}

export function applyLookAll(project: FilmProject, tint: Tint, brightness: number, contrast: number): FilmProject {
  return {
    ...project,
    clips: project.clips.map((c) => ({ ...c, tint, brightness, contrast })),
  };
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
