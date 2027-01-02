import { computed, onUnmounted, ref, shallowRef, watch, type Ref } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { active, activeId, closing, locked, notify, openTool, report, tabs, type Tab } from './store';
import { problems, type Field, type Tool, type Values } from './tools';
import { call } from './bridge';
import { land } from './sendTo/route';

const timing = ['start', 'duration', 'cuts', 'speed'];
// Encoding, metadata, chapter markers and extra files belong to each export.
const sound = [
  'normalize',
  'loudness',
  'denoise',
  'noiseReduction',
  'gainDb',
  'limitPeaks',
  'fadeIn',
  'fadeOut',
  'silences',
  'channelMode',
];
function pick(values: Values, keys: string[]): Values {
  return Object.fromEntries(keys.map((key) => [key, values[key]!]));
}
type Clip = {
  source: OpenedFile;
  revision: number;
  fields: Field[];
  values: Values;
};
interface Visit {
  origin: string;
  handle: string;
  fileRevision: string;
  revision: number;
  timing: Values;
}
function audioVisit(origin: string, clip: Clip) {
  const { source, values, fields, revision } = clip;
  const detail = source.info?.type === 'media' && source.info.details;
  if (
    !detail ||
    !detail.videoTracks ||
    detail.audioTracks !== 1 ||
    !detail.readable ||
    !detail.duration ||
    source.error ||
    !source.revision ||
    values.mute ||
    values.format === 'gif' ||
    values.preset === 'original' ||
    Object.keys(problems(fields, values)).length
  )
    return null;
  const visit = { origin, handle: source.handle, fileRevision: source.revision, revision, timing: pick(values, timing) };
  return { visit, values: { ...visit.timing, ...pick(values, sound) } };
}
const stale = 'The video or its source changed. Open the sound from Video Studio again.';
function returnedSound(visit: Visit, clip: Clip | undefined, audio: OpenedFile | undefined, values: Values) {
  const same = (f: OpenedFile | undefined) => f && !f.error && f.handle === visit.handle && f.revision === visit.fileRevision;
  if (!clip || clip.revision !== visit.revision || !same(clip.source) || !same(audio)) return stale;
  if (timing.some((k) => visit.timing[k] !== values[k] || visit.timing[k] !== clip.values[k]))
    return 'The audio timing changed. Undo changes to trim, cuts or speed before returning.';
  if (sound.every((key) => values[key] === clip.values[key]))
    return 'Adjust sound effects before returning. Export settings stay in Audio Studio.';
  const next = { ...clip.values, ...pick(values, sound) };
  return Object.keys(problems(clip.fields, next)).length ? 'Check the sound settings before returning.' : next;
}

// Both endpoints are live tabs. A saved project cannot create a return route.
const destinations = new WeakMap<Tab, { read: () => Clip | undefined; apply: (next: Values) => void }>();
const visits = new WeakMap<Tab, Visit>();
export function useMediaHandoff(
  props: {
    tab: string;
    tool: Extract<Tool, { view: 'form' }>;
    current?: OpenedFile;
    files: OpenedFile[];
    locked: boolean;
  },
  values: Ref<Values>,
) {
  const tab = tabs.find((t) => t.id === props.tab);
  const visit = shallowRef(tab && visits.get(tab));
  const checking = ref(false);
  let revision = 0;
  let live = true;
  const single = () => (props.files.length === 1 ? props.current : undefined);
  if (visit.value || props.tool.id === 'convert-video')
    watch(
      [values, () => single()?.handle, () => single()?.revision],
      () => {
        revision++;
      },
      { flush: 'sync', deep: true },
    );
  function read(): Clip | undefined {
    const source = single();
    if (props.locked || !source || !live) return;
    return { source, revision, fields: props.tool.fields, values: values.value };
  }
  if (tab && props.tool.id === 'convert-video') destinations.set(tab, { read, apply: (next) => (values.value = next) });
  onUnmounted(() => {
    live = false;
    if (tab) {
      destinations.delete(tab);
      visits.delete(tab);
    }
  });
  const ready = () => live && !locked.value && !closing.value && activeId.value === props.tab && !props.locked;
  function edit() {
    const clip = read();
    if (!ready() || !clip) return;
    const transfer = audioVisit(props.tab, clip);
    if (!transfer) {
      notify(
        'Sound cannot be sent',
        'Use one readable video with one sound track. Keep the sound on and choose a quality that converts the video.',
      );
      return;
    }
    openTool('convert-audio', [clip.source], transfer.values);
    const opened = active.value;
    if (opened.kind === 'tool' && opened.tool === 'convert-audio' && opened.files[0]?.handle === transfer.visit.handle)
      visits.set(opened, transfer.visit);
  }
  const problem = (message: string) => notify('Sound was not applied', message, 'error');
  async function sendBack() {
    const link = visit.value;
    if (!tab || !link || !ready() || checking.value) return;
    const source = single();
    if (!source || source.handle !== link.handle || source.revision !== link.fileRevision) return problem(stale);
    const currentRevision = revision;
    checking.value = true;
    try {
      // Inspect also checks the file identity on disk. Re-read both editors after the wait.
      const inspected = await call('inspect', { handle: source.handle });
      if (!ready()) return;
      if (revision !== currentRevision) return problem('The audio changed during the check. Try again.');
      const origin = tabs.find((t) => t.id === link.origin);
      const destination = origin && destinations.get(origin);
      if (!destination) return problem(stale);
      const next = returnedSound(link, destination.read(), inspected, values.value);
      if (typeof next === 'string') return problem(next);
      destination.apply(next);
      visits.delete(tab);
      visit.value = undefined;
      land({ id: link.origin });
      notify('Sound applied to video', 'The picture and timing are unchanged. Undo reverses this edit.');
    } catch (e) {
      if (ready()) report(e);
    } finally {
      checking.value = false;
    }
  }
  return { edit, sendBack, checking, returning: computed(() => !!visit.value) };
}
