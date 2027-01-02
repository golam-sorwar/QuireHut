import { describe, expect, it } from 'vitest';
import { directAction } from '@/lib/navigate';
import { featuredStudios, findAnything, needsChoice, searchLabel, searchTools } from '@/lib/search';
import { mediaProject, projectData, readMediaProject } from '@/lib/studioProject';
import { start, toolById, tools } from '@/lib/tools';
import { fresh } from '@/lib/studio';
import { createHistory, commitHistory, HISTORY_BYTES } from '@/lib/imageHistory';
import type { OpenedFile } from '@/bindings/OpenedFile';

describe('studio shortcuts', () => {
  it('keeps current names and IDs, with a single entry per editor', () => {
    for (const t of tools) expect(searchTools(t.name)[0]?.id, t.name).toBe(t.id);
    for (const title of ['Image Studio', 'Video Studio', 'Audio Studio']) {
      const id = searchTools(title)[0]!.id;
      expect(featuredStudios().filter((t) => t.id === id)).toHaveLength(1);
      expect(searchLabel('', toolById(id)!)).toBe(title);
    }
  });
  it.each([
    ['remove hiss from a video', 'convert-video', 'denoise'],
    ['remove the audio from my film', 'convert-video', 'mute'],
    ['crop my movie for portrait', 'convert-video', 'crop'],
    ['export soundtrack audio from video', 'convert-audio', 'format'],
    ['make this recording louder', 'convert-audio', 'gainDb'],
    ['normalise my podcast', 'convert-audio', 'normalize'],
    ['fade out the music', 'convert-audio', 'fadeOut'],
  ])('opens a field without changing it for %s', (q, tool, key) => {
    expect(findAnything(q).rows[0]?.key).toBe(tool);
    expect(directAction(q)).toEqual({ tool, values: { $focus: key } });
    const t = toolById(tool)!;
    expect(t.view === 'form' && t.fields.some((f) => f.key === key)).toBe(true);
  });
  it('offers an explicit choice between grain and sound', () => {
    expect(needsChoice('reduce noise')).toBe(true);
    expect(
      searchTools('reduce noise')
        .slice(0, 2)
        .map((t) => searchLabel('reduce noise', t)),
    ).toEqual(['Audio noise', 'Photo grain']);
  });
});

describe('saved studio settings', () => {
  it.each(['convert-video', 'convert-audio'])('checks %s values including hidden controls', (id) => {
    const tool = toolById(id)!;
    if (tool.view !== 'form') throw Error(id);
    const v = start(tool.fields);
    v.gainDb = 3;
    v.cuts = '1-1.5';
    v.silences = '2-3';
    const packed = mediaProject(tool.fields, v);
    expect(packed).not.toBeNull();
    expect(readMediaProject(tool.fields, packed!.data)).toEqual(v);
    for (const bad of [
      { path: 'private' },
      { markers: 'cat' },
      { markers: '0:02 0:01' },
      { gainDb: '3' },
      { gainDb: 30 },
      { silences: 'invalid' },
      { silences: Array(101).fill('1-2').join(';') },
      { format: 'bogus' },
      { picture: true },
    ]) {
      expect(readMediaProject(tool.fields, JSON.stringify({ ...v, ...bad }))).toBeNull();
    }
  });
  it('rejects a project with changed dimensions', () => {
    const file = { info: { type: 'image', width: 320, height: 180, orientation: 1, frames: 1 } } as OpenedFile;
    expect(projectData('{"source":["image",320,180,1,1],"edits":"{}"}', file)).toBe('{}');
    expect(projectData('{"source":["image",180,320,1,1],"edits":"{}"}', file)).toBeNull();
    expect(projectData('null', file)).toBeNull();
  });
  it('drops the oldest large settings before they exceed the undo budget', () => {
    const s = fresh('png', false);
    let history = createHistory(s);
    const padding = ' '.repeat(HISTORY_BYTES / 4);
    history = commitHistory(
      {
        ...history,
        current: { snapshot: history.current.snapshot + padding, label: 'First' },
        past: [{ snapshot: history.current.snapshot + padding, label: 'Oldest' }],
      },
      { ...s, turn: 90 },
    ).history;
    expect(history.past.map((p) => p.label)).toEqual(['First']);
    expect(JSON.parse(history.current.snapshot).turn).toBe(90);
  });
});
