import { describe, expect, it, beforeEach } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import {
  addFiles,
  applyLookAll,
  applyTransitionAll,
  clearSaved,
  commit,
  emptyProject,
  historyOf,
  loadProject,
  moveClipBy,
  removeClip,
  saveDraft,
  updateClip,
} from '@/film/project';

function file(name: string, handle: string): OpenedFile {
  return {
    handle,
    revision: '1',
    name,
    bytes: 100,
    info: { type: 'media', details: { duration: 10, videoTracks: 1, audioTracks: 1, codec: 'h264', readable: true } },
    error: null,
  } as unknown as OpenedFile;
}

describe('film project', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('adds, orders and removes clips', () => {
    let project = emptyProject();
    project = addFiles(project, [file('a.mp4', 'h1'), file('b.mp4', 'h2'), file('c.mp4', 'h3')]);
    expect(project.clips.map((c) => c.name)).toEqual(['a.mp4', 'b.mp4', 'c.mp4']);

    project = moveClipBy(project, project.clips[2]!.id, -2);
    expect(project.clips.map((c) => c.name)).toEqual(['c.mp4', 'a.mp4', 'b.mp4']);

    project = removeClip(project, project.clips[1]!.id);
    expect(project.clips.map((c) => c.name)).toEqual(['c.mp4', 'b.mp4']);
  });

  it('keeps the project after close and open', () => {
    let project = emptyProject();
    project = addFiles(project, [file('trip.mp4', 'h1')]);
    project = updateClip(project, project.clips[0]!.id, { title: 'Intro', volume: 0.5 });
    saveDraft(project);

    const loaded = loadProject();
    expect(loaded?.clips[0]?.name).toBe('trip.mp4');
    expect(loaded?.clips[0]?.title).toBe('Intro');
    expect(loaded?.clips[0]?.volume).toBe(0.5);

    clearSaved();
    expect(loadProject()).toBeNull();
  });

  it('changes only the chosen clip values', () => {
    let project = emptyProject();
    project = addFiles(project, [file('a.mp4', 'h1'), file('b.mp4', 'h2')]);
    const [a, b] = project.clips;
    project = updateClip(project, a!.id, { volume: 0.2, speed: 1.5, brightness: 10, contrast: -5, crop: 'square', fit: 'bars' });
    const nextA = project.clips.find((c) => c.id === a!.id)!;
    const nextB = project.clips.find((c) => c.id === b!.id)!;
    expect(nextA.volume).toBe(0.2);
    expect(nextA.speed).toBe(1.5);
    expect(nextA.brightness).toBe(10);
    expect(nextA.contrast).toBe(-5);
    expect(nextA.crop).toBe('square');
    expect(nextA.fit).toBe('bars');
    expect(nextA.tint).toBe('none');
    expect(nextA.transition).toBe('none');
    expect(nextB.volume).toBe(1);
    expect(nextB.speed).toBe(1);
    expect(nextB.brightness).toBe(0);
    expect(nextB.crop).toBe('none');
  });

  it('applies a transition or look to all clips as one history step', () => {
    let project = emptyProject();
    project = addFiles(project, [file('a.mp4', 'h1'), file('b.mp4', 'h2'), file('c.mp4', 'h3')]);
    const h0 = historyOf(project);

    const withTransition = applyTransitionAll(project, 'fade', 1.2);
    const h1 = commit(h0, withTransition);
    expect(h1.past).toHaveLength(1);
    expect(h1.present.clips.every((c) => c.transition === 'fade' && c.transitionLength === 1.2)).toBe(true);

    const withLook = applyLookAll(h1.present, 'warm', 15, -10);
    const h2 = commit(h1, withLook);
    expect(h2.past).toHaveLength(2);
    expect(h2.present.clips.every((c) => c.tint === 'warm' && c.brightness === 15 && c.contrast === -10)).toBe(true);
    expect(h2.present.clips[0]?.volume).toBe(1);
    expect(h2.present.clips[1]?.speed).toBe(1);
  });
});
