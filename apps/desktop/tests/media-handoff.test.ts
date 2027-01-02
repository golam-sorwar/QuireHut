import { enableAutoUnmount, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { nextTick, ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { active, activeId, openTool, tabs } from '@/lib/store';
import { start, toolById, type Values } from '@/lib/tools';
import { useMediaHandoff } from '@/lib/mediaHandoff';
import { mediaHistory } from '@/lib/mediaHistory';

const inspect = vi.hoisted(() => vi.fn<() => Promise<OpenedFile>>());
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string) => (name === 'inspect' ? inspect() : Promise.resolve(null)),
}));

enableAutoUnmount(afterEach);
afterEach(() => {
  tabs.splice(1);
  activeId.value = 'home';
  inspect.mockReset();
});

const movie = {
  handle: 'source',
  revision: 'source-v1',
  name: 'clip.mp4',
  bytes: 4096,
  error: null,
  info: { type: 'media', details: { duration: 15.315, audioTracks: 1, videoTracks: 1, readable: true } },
} as OpenedFile;
function editor() {
  const tab = active.value;
  if (tab.kind !== 'tool') throw new Error('Expected tool tab');
  const tool = toolById(tab.tool);
  if (tool?.view !== 'form') throw new Error('Expected media form');
  const values = ref<Values>({ ...start(tool.fields), ...tab.values });
  let route!: ReturnType<typeof useMediaHandoff>;
  let history!: ReturnType<typeof mediaHistory>;
  mount({
    setup() {
      history = mediaHistory(values);
      route = useMediaHandoff({ tab: tab.id, tool, current: tab.files[0], files: tab.files, locked: false }, values);
      return () => null;
    },
  });
  return { values, route, history, id: tab.id };
}
const edits = { start: 1.115, duration: 12.017, cuts: '2.015-3.111', speed: 1.25, format: 'mov', crop: 'portrait', gainDb: 1 };
function send() {
  openTool('convert-video', [movie], edits);
  const video = editor();
  video.route.edit();
  const audio = editor();
  expect(audio.route.returning.value).toBe(true);
  return { video, audio };
}
it('applies sound as one undoable edit and keeps the video format and exact timing', async () => {
  const { video, audio } = send();
  expect(audio.values.value).toMatchObject({
    start: edits.start,
    duration: edits.duration,
    cuts: edits.cuts,
    speed: edits.speed,
    format: 'mp3',
    gainDb: 1,
  });
  expect(audio.values.value).not.toHaveProperty('crop');
  audio.values.value = {
    ...audio.values.value,
    format: 'wav',
    gainDb: 4,
    limitPeaks: true,
    silences: '5.008-6.113',
    sampleRate: 24000,
  };
  inspect.mockResolvedValue(movie);
  await audio.route.sendBack();
  await nextTick();
  expect(activeId.value).toBe(video.id);
  expect(video.values.value).toMatchObject({ ...edits, gainDb: 4, limitPeaks: true, silences: '5.008-6.113', sampleRate: null });
  expect(audio.route.returning.value).toBe(false);
  video.history.undo();
  expect(video.values.value).toMatchObject({ ...edits, limitPeaks: false, silences: '' });
});
it('refuses retimed sound or changed source bytes', async () => {
  const { video, audio } = send();
  audio.values.value.gainDb = 8;
  audio.values.value.start = 1.116;
  inspect.mockResolvedValue(movie);
  await audio.route.sendBack();
  expect(video.values.value).toMatchObject(edits);
  audio.values.value.start = edits.start;
  inspect.mockResolvedValue({ ...movie, revision: 'source-v2' });
  await audio.route.sendBack();
  expect(video.values.value).toMatchObject(edits);
  expect(activeId.value).toBe(audio.id);
});
it('refuses changes in either editor while checking the source', async () => {
  const { video, audio } = send();
  audio.values.value.gainDb = 8;
  inspect.mockImplementationOnce(async () => {
    audio.values.value.gainDb = 9;
    return movie;
  });
  await audio.route.sendBack();
  expect(video.values.value).toMatchObject(edits);
  inspect.mockImplementationOnce(async () => {
    video.values.value.crop = 'square';
    return movie;
  });
  await audio.route.sendBack();
  expect(video.values.value).toMatchObject({ ...edits, crop: 'square' });
  expect(activeId.value).toBe(audio.id);
});
