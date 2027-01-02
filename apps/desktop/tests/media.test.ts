import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Field, Tool } from '@/lib/tools';

/** The tools as a computer of this kind shows them. */
async function on(platform: string): Promise<{ video: Tool; audio: Tool }> {
  vi.resetModules();
  vi.spyOn(navigator, 'platform', 'get').mockReturnValue(platform);
  const { mediaTool } = await import('@/lib/media');
  return { video: mediaTool(true), audio: mediaTool(false) };
}
const field = (t: Tool, key: string): Field | undefined => ('fields' in t ? t.fields.find((f) => f.key === key) : undefined);
function codecs(t: Tool): string[] {
  const f = field(t, 'codec');
  return f?.type === 'select' ? f.options.map(([k]) => k) : [];
}

describe('video and sound', () => {
  afterEach(() => vi.restoreAllMocks());

  it('offers only the codecs a system can write', async () => {
    expect(codecs((await on('Linux x86_64')).video)).toEqual(['auto', 'h264', 'av1', 'vp8', 'vp9']);
    expect(codecs((await on('MacIntel')).video)).toContain('hevc');
    expect(codecs((await on('Win32')).video)).toContain('hevc');
  });
  it('offers the graphics card only where it is a choice', async () => {
    expect(field((await on('Win32')).video, 'hardware')).toBeDefined();
    expect(field((await on('Linux x86_64')).video, 'hardware')).toBeUndefined();
    expect(field((await on('MacIntel')).video, 'hardware')).toBeUndefined();
  });
  it('never asks for other software', async () => {
    for (const system of ['Linux x86_64', 'MacIntel', 'Win32']) {
      const { video, audio } = await on(system);
      expect(JSON.stringify([video, audio])).not.toMatch(/ffmpeg|ffprobe|install/i);
    }
  });
  it('reads and writes times and parts', async () => {
    const { readParts, readTime, readTimes, writeParts, writeTime } = await import('@/lib/media');
    expect(['7', '1:05.5', '1:02:03', '0,25', '1:', 'a', '-3'].map(readTime)).toEqual([7, 65.5, 3723, 0.25, null, null, null]);
    expect([0, 65.5, 3723.456, 59.999].map(writeTime)).toEqual(['0:00.00', '1:05.50', '1:02:03.46', '1:00.00']);
    expect(readParts('0:05-0:09, 1:20 – 1:31.5')).toEqual([
      [5, 9],
      [80, 91.5],
    ]);
    expect(readParts('9-5')).toBeNull();
    expect(readParts('1-2,')).toBeNull();
    expect(readParts('1-2,3,5-6')).toBeNull();
    expect(readParts('1-2,3-6')).toEqual([
      [1, 2],
      [3, 6],
    ]);
    expect(readParts('1-2, 3,5-6')).toEqual([
      [1, 2],
      [3.5, 6],
    ]);
    expect(readParts('')).toEqual([]);
    expect(
      readParts(
        writeParts([
          [1.25, 2.5],
          [59.999, 60.001],
        ]),
      ),
    ).toEqual([
      [1.25, 2.5],
      [59.999, 60.001],
    ]);
    expect(readTimes('1:30 4:05.5, 12:00')).toEqual([90, 245.5, 720]);
    expect(readTimes('1:30 x')).toBeNull();
    for (const bad of ['1:99', '1:60:00', '0:60.5', '9'.repeat(500)]) expect(readTime(bad)).toBeNull();
    for (const bad of ['', ',', ' ; ; ', '1:99', '1,2,3']) expect(readTimes(bad)).toBeNull();
    expect(readTimes('0,25 1:02,5; 2:03')).toEqual([0.25, 62.5, 123]);
    expect(readParts('1,5-2,5; 3,5-4,5')).toEqual([
      [1.5, 2.5],
      [3.5, 4.5],
    ]);
  });
  it('validates chosen positions for audio and video before building the request', async () => {
    const { mediaTools } = await import('@/lib/media');
    const { start, problems } = await import('@/lib/tools');
    for (const id of ['split-audio', 'split-video']) {
      const tool = mediaTools.find((t) => t.id === id);
      if (tool?.view !== 'form') throw new Error(id);
      const values = { ...start(tool.fields), by: 'times', times: '1,5 1:15,5' };
      for (const invalid of ['', ';  ;', '1:99'])
        expect(problems(tool.fields, { ...values, times: invalid })).toHaveProperty('times');
      expect(problems(tool.fields, values)).not.toHaveProperty('times');
      expect(tool.build(values, []).steps[0]).toMatchObject({ settings: { times: [1.5, 75.5] } });
    }
  });
  it('asks the engine only for what is shown', async () => {
    const { mediaTools } = await import('@/lib/media');
    const { start } = await import('@/lib/tools');
    const ask = (id: string, more = {}) => {
      const t = mediaTools.find((x) => x.id === id);
      if (t?.view !== 'form') throw new Error(id);
      return t.build({ ...start(t.fields), ...more }, []);
    };
    const settings = (id: string, more = {}) => {
      const s = ask(id, more).steps[0];
      return s?.op === 'media' ? s.settings : {};
    };
    expect(settings('convert-video', { preset: 'email', cuts: '1-2', height: 999 })).toMatchObject({
      maxBytes: 20_000_000,
      height: 480,
      cuts: [[1, 2]],
    });
    expect(() => settings('convert-video', { preset: 'original', cuts: '1-2', fps: 30 })).toThrow(/skip your edits/);
    expect(settings('convert-video', { preset: 'original', mute: true, stripMetadata: true })).toMatchObject({
      mute: true,
      stripMetadata: true,
    });
    expect(settings('convert-video', { crop: 'portrait', cropX: 85 })).toMatchObject({ crop: 'portrait', cropX: 85 });
    expect(settings('convert-video', { crop: 'portrait', fit: 'blur', cropX: 85 })).not.toHaveProperty('cropX');
    expect(settings('convert-audio', { silences: '1.002-2.332', denoise: true, noiseReduction: 8 })).toMatchObject({
      silences: [[1.002, 2.332]],
      noiseReduction: 8,
    });
    expect(settings('convert-video', { mute: true, gainDb: 5, silences: '1-2' })).not.toHaveProperty('silences');
    expect(settings('convert-audio', { gainDb: 5, normalize: true })).not.toHaveProperty('gainDb');
    expect(settings('convert-video')).not.toHaveProperty('maxBytes');
    expect(settings('convert-video', { markers: '2 4 6' })).not.toHaveProperty('markers');
    expect(settings('convert-audio', { normalize: true })).toMatchObject({ loudness: -16 });
    expect(settings('convert-audio')).not.toHaveProperty('loudness');
    expect(settings('split-video', { by: 'size', megabytes: 1.5 })).toMatchObject({ task: 'split', partBytes: 1_500_000 });
    expect(settings('watermark-video', { what: 'picture', position: 'tile' })).toMatchObject({
      picture: true,
      position: 'centre',
    });
    expect(settings('video-subtitles', { do: 'extract', track: 2 })).toMatchObject({ task: 'captions', captionTrack: 1 });
    expect(settings('video-background', { find: 'own', key: '#00ff00' })).toMatchObject({ key: '#00ff00', keyStrength: 0.12 });
    expect(ask('merge-audio').combine).toBe(true);
  });
  it('keeps edits recoverable when someone switches to stream copy', async () => {
    const { mediaTool, copyConflicts } = await import('@/lib/media');
    const { start, problems } = await import('@/lib/tools');
    const tool = mediaTool(true);
    if (tool.view !== 'form') throw new Error(tool.id);
    const v = { ...start(tool.fields), preset: 'original' };
    expect(problems(tool.fields, v)).toEqual({});
    const edits = { ...v, start: 1, duration: 5, crop: 'portrait', fadeOut: 1, normalize: true, cuts: '2-3', silences: '4-5' };
    expect(
      copyConflicts(tool.fields, edits)
        .map((f) => f.key)
        .sort(),
    ).toEqual(['crop', 'cuts', 'duration', 'fadeOut', 'normalize', 'silences', 'start']);
    expect(problems(tool.fields, edits)).toHaveProperty('preset');
    expect(problems(tool.fields, { ...edits, preset: 'balanced', silences: '3-2' })).toHaveProperty('silences');
    expect(tool.build({ ...edits, preset: 'balanced' }, []).steps[0]).toMatchObject({
      settings: { cuts: [[2, 3]], silences: [[4, 5]], crop: 'portrait', start: 1, duration: 5 },
    });
  });
  it('positions the crop on the original even after turning or flipping', async () => {
    const { cropGuide } = await import('@/lib/videoStudio');
    const settings = { crop: 'square', cropX: 15, cropY: 20 };
    expect(cropGuide(settings, 2)).toMatchObject({ horizontal: true, key: 'cropX', size: 0.5, position: 15 });
    expect(cropGuide({ ...settings, flipHorizontal: true }, 2).position).toBe(85);
    const left = cropGuide({ ...settings, rotation: 'left' }, 2);
    expect(left).toMatchObject({ horizontal: true, key: 'cropY', size: 0.5, position: 80 });
    expect(left.along(80)).toBe(20);
    expect(cropGuide({ ...settings, rotation: 'right' }, 0.5)).toMatchObject({
      horizontal: false,
      key: 'cropX',
      size: 0.5,
      position: 85,
    });
  });
  it('coalesces slider changes and drops redo after a new edit', async () => {
    const { nextTick, ref } = await import('vue');
    const { mediaHistory } = await import('@/lib/mediaHistory');
    const values = ref({ crop: 'square', cropX: 10 });
    const history = mediaHistory(values);
    values.value.cropX = 20;
    await nextTick();
    values.value.cropX = 30;
    await nextTick();
    history.undo();
    await nextTick();
    expect(values.value.cropX).toBe(10);
    history.redo();
    await nextTick();
    expect(values.value.cropX).toBe(30);
    history.undo();
    await nextTick();
    values.value.crop = 'portrait';
    await nextTick();
    expect(history.canRedo.value).toBe(false);
  });
  it('undoes each drag as one change, even for replacement forms and ranges', async () => {
    const { nextTick, ref } = await import('vue');
    const { mediaHistory } = await import('@/lib/mediaHistory');
    const values = ref({ start: 0, duration: 20 });
    let gesture = 1;
    const history = mediaHistory(values, () => gesture);
    for (let i = 1; i <= 12; i++) {
      if (i === 7) gesture++;
      values.value = { start: i, duration: 20 - i };
      await nextTick();
    }
    gesture = 0;
    history.undo();
    await nextTick();
    expect(values.value).toEqual({ start: 6, duration: 14 });
    history.undo();
    await nextTick();
    expect(values.value).toEqual({ start: 0, duration: 20 });
    expect(history.canUndo.value).toBe(false);
  });
  it('keeps split points separate from the part selected for export', async () => {
    const { mount } = await import('@vue/test-utils');
    const { default: ClipTimeline } = await import('@/components/ClipTimeline.vue');
    const view = mount(ClipTimeline, {
      props: {
        duration: 12,
        time: 2.312,
        start: 0,
        end: 12,
        removed: [],
        silences: [],
        markers: [8],
        markable: true,
        film: [],
        wave: [],
        video: true,
        playing: false,
        editable: true,
        playable: true,
      },
    });
    await view.get('[aria-label="Playhead"]').trigger('keydown', { key: 's' });
    expect(view.emitted('markers')).toEqual([[[2.312, 8]]]);
    expect(view.emitted('select')).toBeUndefined();
    await view.setProps({ markers: [2.312, 8] });
    await view.findAll('.parts .split-point')[1]!.trigger('click');
    expect(view.emitted('select')).toEqual([[2.312, 8]]);
    await view.get('[aria-label="Remove split at 0:02.312"]').trigger('click');
    expect(view.emitted('markers')?.at(-1)).toEqual([[8]]);
    view.unmount();
  });
  it('says what happens to a track', async () => {
    const { tell } = await import('@/lib/clip');
    const track = { kind: 'audio', codec: 'AAC', language: 'de', channels: 2, deal: 'copy', to: 'AAC', why: '' } as const;
    expect(tell(track)).toEqual({ name: 'Sound · German, AAC, stereo', text: 'copied without loss', lost: false });
    expect(tell({ ...track, deal: 'convert', to: 'Opus' }).text).toBe('converted to Opus');
    expect(tell({ ...track, deal: 'lose', why: 'one-sound' })).toMatchObject({
      text: 'left out, only the first sound track is used',
      lost: true,
    });
  });
});
