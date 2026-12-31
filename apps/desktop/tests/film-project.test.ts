import { describe, expect, it, beforeEach } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { addFiles, clearSaved, emptyProject, loadProject, moveClipBy, removeClip, saveDraft, updateClip } from '@/film/project';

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
});
