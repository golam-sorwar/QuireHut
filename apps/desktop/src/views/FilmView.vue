<script setup lang="ts">
/** Simple video editor: put clips in order, trim them, and save one video. */
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import AppIcon from '@/components/AppIcon.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import { call, asError } from '@/lib/bridge';
import ResultPanel from '@/components/ResultPanel.vue';
import { brief, mediaUrl, type Shown } from '@/lib/clip';
import { explain } from '@/lib/format';
import { writeTime } from '@/lib/media';
import SubtitleEditor from '@/components/SubtitleEditor.vue';
import type { CaptionCue } from '@/lib/subtitles';
import { ended, finished, identify, jobs, notify, report, running, settings, track, underWay } from '@/lib/store';
import {
  addFiles,
  addTitle,
  applyLookAll,
  applyTransitionAll,
  clipEnd,
  clipLength,
  commit,
  duplicateClip,
  emptyProject,
  historyOf,
  loadProject,
  markMissing,
  moveClip,
  moveClipBy,
  redo,
  removeClip,
  saveDraft,
  selectClip,
  selectTransition,
  splitClip,
  trimClipEnd,
  trimClipStart,
  undo,
  updateClip,
  type Clip,
  type ClipKind,
  type FilmHistory,
  type Tint,
} from '@/film/project';
import { clipStarts, keyAction, pxFromTime, snapTargets, snapTime, timeFromPx, totalLength } from '@/film/timeline';

const props = defineProps<{ id: string; files: OpenedFile[] }>();

const history = ref<FilmHistory>(historyOf(emptyProject()));
const project = computed(() => history.value.present);
const clips = computed(() => project.value.clips);
const selected = computed(() => clips.value.find((c) => c.id === project.value.selected) ?? clips.value[0] ?? null);
const transitionFor = computed(() => {
  const id = project.value.transitionFor;
  if (!id) return null;
  const clip = clips.value.find((c) => c.id === id);
  if (!clip) return null;
  const index = clips.value.indexOf(clip);
  if (index <= 0) return null;
  return { clip, index };
});
const panelKind = computed<'transition' | 'title' | 'sound' | 'clip' | 'export' | 'none'>(() => {
  if (showExport.value) return 'export';
  if (transitionFor.value) return 'transition';
  const c = selected.value;
  if (!c) return 'none';
  if (c.kind === 'title') return 'title';
  if (c.kind === 'audio') return 'sound';
  return 'clip';
});
const hasAudio = computed(() => clips.value.some((c) => c.kind === 'audio'));
const player = ref<HTMLVideoElement | null>(null);
const playing = ref(false);
const currentId = ref<string | null>(null);
const pendingAt = ref<number | null>(null);
const notice = ref('');
const recovered = ref(false);
const failed = ref(false);
const light = ref<(Shown & { from: number }) | null>(null);
const sample = ref<Shown | null>(null);
const sampleFailed = ref(false);
const busy = ref<'' | 'light' | 'sample'>('');
const problem = ref('');
let job = '';
let gen = 0;
let saveTimer: number | undefined;

type ExportFormat = 'mp4' | 'webm' | 'mov' | 'gif';
type ExportQuality = 'small' | 'balanced' | 'best';
type FilmShape = '16:9' | '9:16' | '1:1' | '4:5';
const showExport = ref(false);
const showSubtitles = ref(false);
const captionCues = ref<CaptionCue[]>([]);
const captionStyle = ref<'plain' | 'box' | 'soft' | 'outline'>('plain');
const captionPlace = ref<'bottom' | 'top'>('bottom');
const captionSize = ref<'small' | 'medium' | 'large'>('medium');
const CAPTION_KEY = 'quirehut.film.captions';
function saveCaptions() {
  try {
    localStorage.setItem(
      CAPTION_KEY,
      JSON.stringify({
        cues: captionCues.value,
        style: captionStyle.value,
        place: captionPlace.value,
        size: captionSize.value,
      }),
    );
  } catch {
    /* ignore */
  }
}
function loadCaptions() {
  try {
    const raw = localStorage.getItem(CAPTION_KEY);
    if (!raw) return;
    const v = JSON.parse(raw) as {
      cues?: CaptionCue[];
      style?: string;
      place?: string;
      size?: string;
    };
    if (Array.isArray(v.cues)) {
      captionCues.value = v.cues.filter(
        (c) => c && typeof c.start === 'number' && typeof c.end === 'number' && typeof c.text === 'string',
      ) as CaptionCue[];
    }
    if (v.style === 'box' || v.style === 'soft' || v.style === 'outline' || v.style === 'plain') {
      captionStyle.value = v.style;
    }
    if (v.place === 'top' || v.place === 'bottom') captionPlace.value = v.place;
    if (v.size === 'small' || v.size === 'medium' || v.size === 'large') captionSize.value = v.size;
  } catch {
    /* ignore */
  }
}
const exportFormat = ref<ExportFormat>('mp4');
const exportQuality = ref<ExportQuality>('balanced');
const filmShape = ref<FilmShape>('16:9');
const sizeLimitMb = ref<number | null>(null);
const exportJob = ref('');
const exportStarting = ref(false);
const exportStartedAt = ref<number | null>(null);

const exportFormats: [ExportFormat, string][] = [
  ['mp4', 'MP4'],
  ['webm', 'WebM'],
  ['mov', 'MOV'],
  ['gif', 'GIF'],
];
const qualityOptions: [ExportQuality, string][] = [
  ['small', 'Small'],
  ['balanced', 'Balanced'],
  ['best', 'Best'],
];
const shapeOptions: [FilmShape, string][] = [
  ['16:9', 'Wide · 16:9'],
  ['9:16', 'Tall · 9:16'],
  ['1:1', 'Square · 1:1'],
  ['4:5', 'Portrait · 4:5'],
];

function shapeSize(shape: FilmShape): { width: number; height: number } {
  switch (shape) {
    case '9:16':
      return { width: 1080, height: 1920 };
    case '1:1':
      return { width: 1080, height: 1080 };
    case '4:5':
      return { width: 1080, height: 1350 };
    case '16:9':
    default:
      return { width: 1920, height: 1080 };
  }
}

const exportEstimate = computed(() => {
  const secs = Math.max(0, total.value);
  const q = exportQuality.value;
  // Rough video bitrate kbps by quality and shape/format.
  const base = q === 'small' ? 1200 : q === 'best' ? 5000 : 3000;
  const gif = exportFormat.value === 'gif';
  const videoKbps = gif ? (q === 'small' ? 3000 : q === 'best' ? 9000 : 6000) : base;
  const audioKbps = gif ? 0 : 128;
  const byBitrate = ((videoKbps + audioKbps) * 1000 * secs) / 8;
  const limit = sizeLimitMb.value && sizeLimitMb.value > 0 ? sizeLimitMb.value * 1024 * 1024 : null;
  const bytes = limit ? Math.min(byBitrate, limit) : byBitrate;
  return { bytes, seconds: secs, limited: !!limit && limit < byBitrate };
});

function formatBytes(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB'];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 10 || i === 0 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`;
}

const exportState = computed(() => (exportJob.value ? jobs.get(exportJob.value) : undefined));
const exportRunning = computed(() => exportStarting.value || underWay(exportJob.value));
const exportStatus = computed(() => {
  const s = exportState.value;
  if (!s) return '';
  if (s.state === 'completed') return 'Done';
  if (s.state === 'failed') return 'Could not make the film';
  if (s.state === 'cancelled') return 'Cancelled';
  const item = s.items.find((i) => i.state === 'running' || i.state === 'committing');
  if (!item) return s.state === 'paused' ? 'Paused' : 'Waiting';
  const total = item.total ?? 0;
  const done = item.done ?? 0;
  if (total > 0) {
    const pct = Math.max(0, Math.min(100, Math.round((done / total) * 100)));
    return `${pct}%`;
  }
  return 'Working…';
});
const exportTimeLeft = computed(() => {
  const s = exportState.value;
  if (!s || !exportStartedAt.value) return '';
  const item = s.items.find((i) => i.state === 'running' || i.state === 'committing');
  if (!item || !item.total || item.total <= 0 || !item.done) return '';
  const pct = Math.max(0.01, Math.min(0.99, item.done / item.total));
  const elapsed = (Date.now() - exportStartedAt.value) / 1000;
  if (elapsed < 2) return '';
  const left = Math.max(1, Math.round((elapsed / pct) * (1 - pct)));
  if (left < 60) return `About ${left}s left`;
  const m = Math.floor(left / 60);
  const sec = left % 60;
  return `About ${m}m ${sec}s left`;
});

function fileRevision(handle: string): string {
  const f = props.files.find((x) => x.handle === handle);
  return f?.revision ?? '';
}

function toCropPosition(pos: Clip['cropPosition']): 'center' | 'top' | 'bottom' | 'left' | 'right' {
  if (pos === 'top' || pos === 'bottom' || pos === 'left' || pos === 'right') return pos;
  return 'center';
}

function toFit(fit: Clip['fit']): 'cover' | 'contain' | 'blur' | 'fill' {
  if (fit === 'bars') return 'contain';
  if (fit === 'blur') return 'blur';
  return 'cover';
}

function transitionKind(t: Clip['transition']): 'none' | 'fade' | 'slide' {
  if (t === 'fade' || t === 'slide') return t;
  return 'none';
}

function filmSize() {
  return shapeSize(filmShape.value);
}

function buildFilm() {
  const { width, height } = filmSize();
  const inputs: { handle: string; revision: string }[] = [];
  const indexOf = (handle: string) => {
    let i = inputs.findIndex((x) => x.handle === handle);
    if (i < 0) {
      i = inputs.length;
      inputs.push({ handle, revision: fileRevision(handle) });
    }
    return i;
  };

  const visual = clips.value.filter((c) => (c.kind === 'video' || c.kind === 'picture') && !c.missing && c.handle);
  const soundClips = clips.value.filter((c) => c.kind === 'audio' && !c.missing && c.handle);
  const titleClips = clips.value.filter((c) => c.kind === 'title' && (c.title || '').trim());

  const filmClips = visual.map((c) => {
    const startMs = Math.max(0, Math.round((c.start || 0) * 1000));
    const end = clipEnd(c);
    const endMs = end > 0 ? Math.max(startMs + 40, Math.round(end * 1000)) : 0;
    const speed = Math.max(0.25, Math.min(4, c.speed ?? 1));
    const vol = Math.max(0, Math.min(1, c.volume ?? 1));
    const cropShape = c.crop ?? 'none';
    // Map named shape to a crop by using cover/fit; engine crops to canvas. We keep the crop rect null
    // and rely on fit+canvas. If a specific crop shape different from film shape was chosen, we express
    // it by setting a crop aspect via fit cover on a target - simplest: store no rect, engine uses fit.
    // The place of cut is honoured through crop_position.
    void cropShape;
    return {
      input: indexOf(c.handle),
      from: startMs,
      to: endMs,
      speed,
      volume: vol,
      muted: vol === 0,
      deshake: c.deshake === true,
      look: {
        brightness: c.brightness ?? 0,
        contrast: c.contrast ?? 0,
        saturation: 0,
        vibrance: 0,
        hue: 0,
        temperature: c.tint === 'warm' ? 25 : c.tint === 'cool' ? -25 : 0,
        tint: 0,
        exposure: 0,
        gamma: 1,
        shadows: 0,
        highlights: 0,
        whites: 0,
        blacks: 0,
        clarity: 0,
        fade: 0,
        vignette: 0,
        grain: 0,
        sharpen: 0,
        blur: 0,
        grayscale: c.tint === 'mono',
      },
      crop: null,
      fit: toFit(c.fit),
      cropPosition: toCropPosition(c.cropPosition),
      turn: 0,
      into: { kind: transitionKind(c.transition), seconds: c.transition === 'none' ? 0 : Math.max(0, c.transitionLength ?? 0.5) },
    };
  });

  // Titles: place them at their timeline position.
  const startsArr = clipStarts(clips.value);
  const titles = titleClips.map((c) => {
    const i = clips.value.indexOf(c);
    const at = i >= 0 ? (startsArr[i] ?? 0) : 0;
    const len = clipLength(c);
    const place = c.titlePlace === 'top' ? 'top' : c.titlePlace === 'bottom' ? 'bottom' : 'center';
    return {
      text: (c.title || '').trim(),
      from: Math.round(at * 1000),
      to: Math.round((at + len) * 1000),
      place,
      size: c.titleStyle === 'bold' ? 64 : 48,
      colour: '#ffffff',
      background: c.titleStyle === 'card' ? '#000000' : null,
      kind: 'plain',
    };
  });

  const sounds = soundClips.map((c) => {
    const i = clips.value.indexOf(c);
    const at = i >= 0 ? (startsArr[i] ?? 0) : 0;
    const startMs = Math.max(0, Math.round((c.start || 0) * 1000));
    const end = clipEnd(c);
    const endMs = end > 0 ? Math.max(startMs + 40, Math.round(end * 1000)) : 0;
    return {
      input: indexOf(c.handle),
      from: startMs,
      to: endMs,
      at: Math.round(at * 1000),
      volume: Math.max(0, Math.min(1, c.volume ?? 1)),
      fadeIn: Math.round((c.fadeIn ?? 0) * 1000),
      fadeOut: Math.round((c.fadeOut ?? 0) * 1000),
      duck: c.duck === true,
      repeat: false,
      loud: false,
    };
  });

  return {
    film: {
      version: 1,
      width,
      height,
      fps: 30,
      clips: filmClips,
      titles,
      overlays: [],
      sounds,
      subtitles: captionCues.value
        .filter((c) => c.text.trim() && c.end > c.start)
        .map((c) => ({
          text: c.text,
          from: Math.round(c.start * 1000),
          to: Math.round(c.end * 1000),
        })),
      loud: false,
    },
    inputs,
  };
}

async function startExport() {
  if (exportStarting.value || exportRunning.value) return;
  if (!clips.value.some((c) => (c.kind === 'video' || c.kind === 'picture') && !c.missing && c.handle)) {
    notify('Add at least one clip before exporting');
    return;
  }
  const { film, inputs } = buildFilm();
  if (!inputs.length || !film.clips.length) {
    notify('Add at least one clip before exporting');
    return;
  }
  exportStarting.value = true;
  try {
    const qMap: Record<ExportQuality, number> = { small: 1, balanced: 2, best: 3 };
    const maxBytes = sizeLimitMb.value && sizeLimitMb.value > 0 ? Math.round(sizeLimitMb.value * 1024 * 1024) : null;
    const id = await call('start', {
      request: {
        schema: 1,
        inputs,
        steps: [
          {
            op: 'make-film',
            film,
            format: exportFormat.value,
            quality: qMap[exportQuality.value],
            maxBytes,
          } as unknown as Operation,
        ],
        pattern: `film.{ext}`,
        combine: true,
        resource: settings.resource,
      },
    });
    await track(id);
    exportJob.value = id;
    exportStartedAt.value = Date.now();
    void finished(id).catch(report);
  } catch (e) {
    report(e);
  } finally {
    exportStarting.value = false;
  }
}

const zoom = ref(80);
const playhead = ref(0);
const timelineRef = ref<HTMLElement | null>(null);
const laneRef = ref<HTMLElement | null>(null);
const scrollLeft = ref(0);
const laneWidth = ref(800);
const dragging = ref<{
  id: string;
  mode: 'move' | 'trim-start' | 'trim-end';
  startX: number;
  origin: number;
  endOrigin: number;
  moved: boolean;
} | null>(null);
const titleDrag = ref<{ startX: number; startY: number; x: number; y: number } | null>(null);
let dragStart: typeof project.value | null = null;
const contextMenu = ref<InstanceType<typeof ContextMenu> | null>(null);
const scrub = ref(false);

const rows: { kind: ClipKind; label: string }[] = [
  { kind: 'video', label: 'Clips' },
  { kind: 'picture', label: 'Pictures' },
  { kind: 'title', label: 'Titles' },
  { kind: 'audio', label: 'Sound' },
];

function apply(next: typeof project.value) {
  history.value = commit(history.value, next);
}

function set(next: typeof project.value) {
  history.value = { ...history.value, present: next };
}

function pick(id: string) {
  history.value = commit(history.value, selectClip(project.value, id));
  currentId.value = id;
  failed.value = false;
  releaseLight();
}

function addClipFiles(files: OpenedFile[]) {
  apply(addFiles(project.value, files));
}

async function addClips() {
  try {
    const picked = await call('pickFiles', { many: true, kinds: ['media', 'image'] });
    const files: OpenedFile[] = [];
    for (const raw of picked) {
      const f = await identify(raw);
      if (f.error) {
        const x = explain(f.error);
        notify(`${f.name}: ${x.title}`, x.next, 'error');
        continue;
      }
      if (f.info?.type !== 'media' && f.info?.type !== 'image') {
        notify(`${f.name}: not a file that can go on the timeline`);
        continue;
      }
      files.push(f);
    }
    addClipFiles(files);
  } catch (e) {
    report(e);
  }
}

function addTitleClip() {
  apply(addTitle(project.value));
}

function removeSelected() {
  const c = selected.value;
  if (!c) return;
  apply(removeClip(project.value, c.id));
  if (currentId.value === c.id) {
    currentId.value = project.value.selected;
    failed.value = false;
    releaseLight();
  }
}

function removeById(id: string) {
  apply(removeClip(project.value, id));
  if (currentId.value === id) {
    currentId.value = project.value.selected;
    failed.value = false;
    releaseLight();
  }
}

function move(step: number) {
  if (!selected.value) return;
  apply(moveClipBy(project.value, selected.value.id, step));
}

function patch(patchValue: Partial<Clip>) {
  if (!selected.value) return;
  apply(updateClip(project.value, selected.value.id, patchValue));
}

const current = computed(() => clips.value.find((c) => c.id === currentId.value) ?? selected.value ?? clips.value[0] ?? null);

const playerSrc = computed(() => {
  if (light.value) return light.value.url;
  const c = current.value;
  if (!c || c.missing) return '';
  return mediaUrl(c.handle);
});

const playerOffset = computed(() => light.value?.from ?? 0);

async function playFromClip(clip: Clip, at: number) {
  currentId.value = clip.id;
  failed.value = false;
  pendingAt.value = at;
  playing.value = true;
  await nextTick();
  const el = player.value;
  if (!el) return;
  el.volume = Math.max(0, Math.min(1, clip.volume));
  el.playbackRate = Math.max(0.25, Math.min(4, clip.speed ?? 1));
  const seek = Math.max(0, clip.start + at - playerOffset.value);
  try {
    if (el.readyState >= 1) el.currentTime = seek;
  } catch {
    // will seek on load
  }
  try {
    await el.play();
  } catch {
    // will play after load
  }
}

async function togglePlay() {
  const el = player.value;
  if (!el) return;
  if (playing.value) {
    el.pause();
    playing.value = false;
    return;
  }
  const clip = current.value ?? clips.value.find((c) => !c.missing) ?? null;
  if (!clip) return;
  if (!currentId.value) currentId.value = clip.id;
  await playFromClip(current.value ?? clip, 0);
}

function onPause() {
  playing.value = false;
}

function onTime() {
  const el = player.value;
  const c = current.value;
  if (!el || !c) return;
  const now = el.currentTime + playerOffset.value;
  const end = clipEnd(c);
  if (end > 0 && now >= end - 0.05) {
    void nextClip();
  }
  syncPlayhead();
}

async function nextClip() {
  const i = clips.value.findIndex((c) => c.id === current.value?.id);
  const next = clips.value.slice(i + 1).find((c) => !c.missing);
  if (!next) {
    const el = player.value;
    if (el) {
      el.pause();
      playing.value = false;
    }
    return;
  }
  await playFromClip(next, 0);
}

function onError() {
  const c = current.value;
  if (!c) return;
  failed.value = true;
  playing.value = false;
}

async function useMissing() {
  const c = current.value;
  if (!c) return;
  apply(markMissing(project.value, c.id, true));
  notify(`${c.name} is missing`, 'The file could not be opened. You can remove it from the project.');
}

function releaseLight() {
  const s = light.value;
  light.value = null;
  if (s) void nextTick(() => s.release());
}

function releaseSample() {
  const s = sample.value;
  sample.value = null;
  if (s) void nextTick(() => s.release());
}

function stop() {
  gen++;
  if (job) void call('cancel', { job }).catch(() => undefined);
  job = '';
  busy.value = '';
}

async function preparePreview() {
  const c = current.value;
  if (!c || busy.value) return;
  const mine = ++gen;
  busy.value = 'light';
  problem.value = '';
  try {
    const file = { handle: c.handle, revision: '', name: c.name, bytes: 0, info: null, error: null } as unknown as OpenedFile;
    const made = await brief(
      file,
      { op: 'media', format: 'webm', settings: { task: 'proxy', start: c.start || 0 } } as unknown as Operation,
      [],
      (id) => {
        if (mine === gen) job = id;
        else void call('cancel', { job: id }).catch(() => undefined);
      },
    );
    if (mine === gen) {
      releaseLight();
      light.value = { ...made, from: c.start || 0 };
      failed.value = false;
      await nextTick();
      const el = player.value;
      if (el) {
        try {
          el.currentTime = 0;
          await el.play();
          playing.value = true;
        } catch {
          /* show the preview */
        }
      }
    } else {
      made.release();
    }
  } catch (e) {
    const info = asError(e);
    if (mine === gen && info.code !== 'cancelled') problem.value = explain(info).title;
  } finally {
    if (mine === gen) {
      busy.value = '';
      job = '';
    }
  }
}

async function showExactly() {
  const c = current.value ?? clips.value[0];
  if (!c || busy.value) return;
  const mine = ++gen;
  busy.value = 'sample';
  problem.value = '';
  sampleFailed.value = false;
  try {
    const file = { handle: c.handle, revision: '', name: c.name, bytes: 0, info: null, error: null } as unknown as OpenedFile;
    const len = clipLength(c);
    const settings: Record<string, unknown> = {
      start: c.start || 0,
      duration: Math.min(len > 0 ? len : 5, 5),
    };
    const made = await brief(file, { op: 'media', format: 'mp4', settings } as unknown as Operation, [], (id) => {
      if (mine === gen) job = id;
      else void call('cancel', { job: id }).catch(() => undefined);
    });
    if (mine === gen) {
      releaseSample();
      sample.value = made;
    } else {
      made.release();
    }
  } catch (e) {
    const info = asError(e);
    if (mine === gen && info.code !== 'cancelled') problem.value = explain(info).title;
  } finally {
    if (mine === gen) {
      busy.value = '';
      job = '';
    }
  }
}

function tintFilter(tint: Tint): string {
  switch (tint) {
    case 'warm':
      return 'saturate(1.1) sepia(0.2) hue-rotate(-8deg)';
    case 'cool':
      return 'saturate(0.95) hue-rotate(12deg) brightness(1.02)';
    case 'mono':
      return 'grayscale(1)';
    case 'sepia':
      return 'sepia(0.85)';
    default:
      return 'none';
  }
}

const overlayStyle = computed(() => {
  const c = current.value;
  if (!c) return {};
  const parts = [tintFilter(c.tint)];
  const b = typeof c.brightness === 'number' ? c.brightness : 0;
  const k = typeof c.contrast === 'number' ? c.contrast : 0;
  if (b) parts.push(`brightness(${1 + b / 200})`);
  if (k) parts.push(`contrast(${1 + k / 200})`);
  const filter = parts.filter((p) => p !== 'none').join(' ') || 'none';
  return { filter };
});

function onLoaded() {
  const c = current.value;
  const el = player.value;
  if (!c || !el) return;
  el.volume = Math.max(0, Math.min(1, c.volume));
  el.playbackRate = Math.max(0.25, Math.min(4, c.speed ?? 1));
  if (!light.value && c.duration <= 0 && Number.isFinite(el.duration) && el.duration > 0) {
    set(updateClip(project.value, c.id, { duration: el.duration }));
  }
  const at = pendingAt.value;
  if (at !== null) {
    const target = Math.max(0, c.start + at - playerOffset.value);
    try {
      el.currentTime = target;
    } catch {
      /* ignore */
    }
    pendingAt.value = null;
    if (playing.value) void el.play().catch(() => undefined);
    return;
  }
  if (el.currentTime < c.start - playerOffset.value) {
    try {
      el.currentTime = Math.max(0, c.start - playerOffset.value);
    } catch {
      /* ignore */
    }
  }
}

function doUndo() {
  history.value = undo(history.value);
}
function doRedo() {
  history.value = redo(history.value);
}

function saveNow() {
  try {
    saveDraft(project.value);
  } catch {
    /* ignore */
  }
  saveCaptions();
}

function onDrop(event: DragEvent) {
  const items = event.dataTransfer?.files;
  if (!items?.length) return;
  event.preventDefault();
  void (async () => {
    try {
      notify('Use Add clips to choose videos', 'Dropped files from outside can be added with the Add clips button.');
    } catch (e) {
      report(e);
    }
  })();
}

function dragOver(event: DragEvent) {
  event.preventDefault();
}

watch(
  project,
  (p) => {
    window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => {
      try {
        saveDraft(p);
      } catch {
        /* ignore */
      }
    }, 300);
  },
  { deep: true },
);

watch(
  [captionCues, captionStyle, captionPlace, captionSize],
  () => {
    saveCaptions();
  },
  { deep: true },
);

watch(currentId, () => {
  failed.value = false;
  problem.value = '';
  releaseLight();
});

watch(
  () => {
    const c = current.value;
    return c ? `${c.id}:${c.volume}:${c.speed ?? 1}` : '';
  },
  () => {
    const el = player.value;
    const c = current.value;
    if (!el || !c) return;
    el.volume = Math.max(0, Math.min(1, c.volume));
    el.playbackRate = Math.max(0.25, Math.min(4, c.speed ?? 1));
  },
);

function saveIfLeaving() {
  if (document.visibilityState === 'hidden') saveNow();
}

onMounted(() => {
  running.set(props.id, () => exportStarting.value || underWay(exportJob.value));
  const saved = loadProject();
  if (saved && saved.clips.length) {
    history.value = historyOf(saved);
    recovered.value = true;
    currentId.value = saved.selected ?? saved.clips[0]?.id ?? null;
    notice.value = 'A video project was restored.';
  }
  loadCaptions();
  if (props.files.length) {
    addClipFiles(props.files);
  }
  if (!currentId.value) currentId.value = clips.value[0]?.id ?? null;
  window.addEventListener('keydown', onKey);
  window.addEventListener('pointermove', onPointerMove);
  window.addEventListener('pointerup', onPointerUp);
  window.addEventListener('resize', resizeLane);
  window.addEventListener('pagehide', saveNow);
  document.addEventListener('visibilitychange', saveIfLeaving);
});

onUnmounted(() => {
  window.clearTimeout(saveTimer);
  saveNow();
  stop();
  releaseLight();
  releaseSample();
  running.delete(props.id);
  window.removeEventListener('keydown', onKey);
  window.removeEventListener('pointermove', onPointerMove);
  window.removeEventListener('pointerup', onPointerUp);
  window.removeEventListener('resize', resizeLane);
  window.removeEventListener('pagehide', saveNow);
  document.removeEventListener('visibilitychange', saveIfLeaving);
});

const canUndo = computed(() => history.value.past.length > 0);
const canRedo = computed(() => history.value.future.length > 0);

const menus = computed(() => ({
  Project: [
    { label: 'Add clips…', run: () => void addClips(), icon: 'open' as const },
    { label: 'Undo', run: doUndo, disabled: !canUndo.value, icon: 'undo' as const },
    { label: 'Redo', run: doRedo, disabled: !canRedo.value, icon: 'redo' as const },
  ],
}));

const totalLabel = computed(() => {
  const n = clips.value.length;
  return n ? `${n} clip${n === 1 ? '' : 's'}` : 'No clips';
});

function setStart(v: string) {
  const n = Number(v);
  if (Number.isFinite(n) && n >= 0) patch({ start: n });
}
function setEnd(v: string) {
  if (v === '') {
    patch({ end: null });
    return;
  }
  const n = Number(v);
  if (Number.isFinite(n) && n >= 0) patch({ end: n });
}
function setVolume(v: string) {
  const n = Number(v);
  if (Number.isFinite(n)) patch({ volume: Math.max(0, Math.min(1, n)) });
}
function setSpeed(v: string) {
  const n = Number(v);
  if (Number.isFinite(n)) patch({ speed: Math.max(0.25, Math.min(4, n)) });
}
function setFadeIn(v: string) {
  const n = Number(v);
  if (Number.isFinite(n)) patch({ fadeIn: Math.max(0, Math.min(60, n)) });
}
function setFadeOut(v: string) {
  const n = Number(v);
  if (Number.isFinite(n)) patch({ fadeOut: Math.max(0, Math.min(60, n)) });
}
function setBrightness(v: string) {
  const n = Number(v);
  if (Number.isFinite(n)) patch({ brightness: Math.max(-100, Math.min(100, n)) });
}
function setContrast(v: string) {
  const n = Number(v);
  if (Number.isFinite(n)) patch({ contrast: Math.max(-100, Math.min(100, n)) });
}
function setTransitionLength(v: string) {
  const n = Number(v);
  if (Number.isFinite(n)) patch({ transitionLength: Math.max(0, Math.min(5, n)) });
}
function setTitlePlace(v: string) {
  const place = v === 'top' || v === 'bottom' ? v : 'center';
  const y = place === 'top' ? 18 : place === 'bottom' ? 82 : 50;
  patch({ titlePlace: place, titleX: 50, titleY: y });
}
function pickTransition(clipId: string) {
  history.value = { ...history.value, present: selectTransition(project.value, clipId) };
}
function applyTransitionToAll() {
  const c = transitionFor.value?.clip ?? selected.value;
  if (!c) return;
  apply(applyTransitionAll(project.value, c.transition, c.transitionLength ?? 0.5));
}
function applyLookToAll() {
  const c = selected.value;
  if (!c) return;
  apply(applyLookAll(project.value, c.tint, c.brightness ?? 0, c.contrast ?? 0));
}

function selectAndLoad(id: string) {
  pick(id);
  const c = clips.value.find((x) => x.id === id);
  if (c) void playFromClip(c, 0).catch(() => undefined);
}

const pxPerSecond = computed(() => zoom.value);
const total = computed(() => totalLength(clips.value));
const starts = computed(() => clipStarts(clips.value));

const rowItems = computed(() => {
  const out = new Map<ClipKind, { clip: Clip; index: number; at: number; len: number }[]>();
  for (const r of rows) out.set(r.kind, []);
  clips.value.forEach((clip, index) => {
    const at = starts.value[index] ?? 0;
    const len = clipLength(clip);
    const list = out.get(clip.kind) ?? out.get('video')!;
    list.push({ clip, index, at, len });
  });
  return out;
});

const laneTotalPx = computed(() =>
  Math.max(laneWidth.value - 120, pxFromTime(Math.max(total.value, 10), pxPerSecond.value) + 80),
);

function resizeLane() {
  const el = timelineRef.value;
  if (el) laneWidth.value = el.clientWidth;
}

function onLaneScroll(event: Event) {
  scrollLeft.value = (event.target as HTMLElement).scrollLeft;
}

const visibleWindow = computed(() => {
  const left = scrollLeft.value - 96;
  const right = scrollLeft.value + laneWidth.value - 96;
  return { left: left - 300, right: right + 300 };
});

function isVisible(at: number, len: number) {
  const left = pxFromTime(at, pxPerSecond.value);
  const right = pxFromTime(at + len, pxPerSecond.value);
  return right >= visibleWindow.value.left && left <= visibleWindow.value.right;
}

function syncPlayhead() {
  const c = current.value;
  const el = player.value;
  if (!c || !el) return;
  const index = clips.value.findIndex((x) => x.id === c.id);
  const base = index >= 0 ? (starts.value[index] ?? 0) : 0;
  const inside = Math.max(0, el.currentTime + playerOffset.value - c.start);
  playhead.value = base + Math.min(inside, clipLength(c));
}

function seekPlayhead(time: number) {
  const t = Math.max(0, Math.min(time, total.value));
  playhead.value = t;
  // find clip at time
  let at = 0;
  for (let i = 0; i < clips.value.length; i++) {
    const c = clips.value[i]!;
    const len = clipLength(c);
    const next = at + len;
    if (t < next || i === clips.value.length - 1) {
      pick(c.id);
      const offset = Math.max(0, Math.min(len, t - at));
      const el = player.value;
      if (el) {
        try {
          el.currentTime = Math.max(0, c.start + offset - playerOffset.value);
        } catch {
          /* ignore */
        }
      }
      return;
    }
    at = next;
  }
}

function onRulerDown(event: PointerEvent) {
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  const x = event.clientX - rect.left + (timelineRef.value?.scrollLeft ?? 0) - 96;
  seekPlayhead(timeFromPx(x, pxPerSecond.value));
  scrub.value = true;
}

function splitSelected() {
  const c = selected.value;
  if (!c) return;
  // split at playhead position inside this clip
  const index = clips.value.findIndex((x) => x.id === c.id);
  const base = index >= 0 ? (starts.value[index] ?? 0) : 0;
  const at = playhead.value - base;
  const len = clipLength(c);
  if (at <= 0.05 || at >= len - 0.05) {
    notify('Move the playhead inside the clip to split it');
    return;
  }
  apply(splitClip(project.value, c.id, at));
}

function duplicateSelected() {
  const c = selected.value;
  if (!c) return;
  apply(duplicateClip(project.value, c.id));
}

function zoomBy(factor: number) {
  zoom.value = Math.max(20, Math.min(300, Math.round(zoom.value * factor)));
}

function clipX(at: number) {
  return pxFromTime(at, pxPerSecond.value);
}

function onTitleDown(event: PointerEvent) {
  const c = selected.value;
  if (!c) return;
  event.preventDefault();
  event.stopPropagation();
  (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
  dragStart = project.value;
  titleDrag.value = { startX: event.clientX, startY: event.clientY, x: c.titleX ?? 50, y: c.titleY ?? 50 };
}

function onBlockDown(event: PointerEvent, id: string, mode: 'move' | 'trim-start' | 'trim-end') {
  if (event.button !== 0) return;
  const c = clips.value.find((x) => x.id === id);
  if (!c) return;
  event.preventDefault();
  (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
  pick(id);
  dragStart = project.value;
  dragging.value = {
    id,
    mode,
    startX: event.clientX,
    origin: c.start,
    endOrigin: clipEnd(c),
    moved: false,
  };
}

function onPointerMove(event: PointerEvent) {
  const td = titleDrag.value;
  if (td && player.value && selected.value) {
    const rect = player.value.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) {
      const dx = ((event.clientX - td.startX) / rect.width) * 100;
      const dy = ((event.clientY - td.startY) / rect.height) * 100;
      const x = Math.max(5, Math.min(95, td.x + dx));
      const y = Math.max(5, Math.min(95, td.y + dy));
      set(updateClip(project.value, selected.value.id, { titleX: Math.round(x), titleY: Math.round(y) }));
    }
    return;
  }
  if (scrub.value) {
    const el = timelineRef.value;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const x = event.clientX - rect.left + el.scrollLeft - 96;
    seekPlayhead(timeFromPx(x, pxPerSecond.value));
    return;
  }
  const d = dragging.value;
  if (!d) return;
  const dx = event.clientX - d.startX;
  if (Math.abs(dx) > 2) d.moved = true;
  const dt = timeFromPx(dx, pxPerSecond.value);
  const clip = clips.value.find((c) => c.id === d.id);
  if (!clip) return;
  const index = clips.value.indexOf(clip);
  const baseAt = starts.value[index] ?? 0;
  const targets = snapTargets(clips.value, playhead.value, d.id);
  const radius = timeFromPx(8, pxPerSecond.value);
  if (d.mode === 'trim-start') {
    let next = Math.max(0, Math.min(d.origin + dt, d.endOrigin - 0.05));
    const abs = baseAt;
    const snapped = snapTime(abs + (next - d.origin), targets, radius);
    if (snapped.snapped !== null) next = Math.max(0, Math.min(d.origin + (snapped.value - abs), d.endOrigin - 0.05));
    set(updateClip(project.value, d.id, { start: next }));
  } else if (d.mode === 'trim-end') {
    const limit = clip.duration > 0 ? clip.duration : d.endOrigin + Math.max(0, dt);
    let next = Math.max(d.origin + 0.05, Math.min(d.endOrigin + dt, limit));
    const rightEdge = baseAt + (next - clip.start);
    const snapped = snapTime(rightEdge, targets, radius);
    if (snapped.snapped !== null) {
      const snappedNext = clip.start + (snapped.value - baseAt);
      next = Math.max(d.origin + 0.05, Math.min(snappedNext, limit));
    }
    set(updateClip(project.value, d.id, { end: Math.abs(next - clip.duration) < 0.01 && clip.duration > 0 ? null : next }));
  } else if (d.mode === 'move') {
    const lane = laneRef.value;
    if (!lane) return;
    const rect = lane.getBoundingClientRect();
    const x = event.clientX - rect.left + lane.scrollLeft - 96;
    const raw = Math.max(0, timeFromPx(x, pxPerSecond.value));
    const time = snapTime(raw, targets, radius).value;
    const ids = clips.value.map((c) => c.id);
    const from = ids.indexOf(d.id);
    if (from < 0) return;
    let to = 0;
    for (let i = 0; i < clips.value.length; i++) {
      const at = starts.value[i] ?? 0;
      const len = clipLength(clips.value[i]!);
      if (time > at + len / 2) to = i + 1;
    }
    if (to > from) to = to - 1;
    to = Math.max(0, Math.min(to, clips.value.length - 1));
    if (to !== from) {
      set(moveClip(project.value, d.id, to));
    }
  }
}

function onPointerUp() {
  if (titleDrag.value) {
    const before = dragStart;
    titleDrag.value = null;
    dragStart = null;
    if (before) {
      const after = project.value;
      if (JSON.stringify(before) !== JSON.stringify(after)) {
        history.value = commit({ ...history.value, present: before }, after);
      }
    }
    return;
  }
  if (scrub.value) scrub.value = false;
  const d = dragging.value;
  if (!d) return;
  dragging.value = null;
  const before = dragStart;
  dragStart = null;
  if (before) {
    const after = project.value;
    if (JSON.stringify(before) !== JSON.stringify(after)) {
      history.value = commit({ ...history.value, present: before }, after);
    }
  }
}

function menuItemsFor(id: string) {
  const c = clips.value.find((x) => x.id === id);
  if (!c) return [];
  const idx = clips.value.indexOf(c);
  return [
    { label: 'Split at playhead', icon: 'split' as const, run: () => splitSelected() },
    { label: 'Duplicate', icon: 'copy' as const, run: () => duplicateSelected() },
    { label: 'Delete', icon: 'trash' as const, danger: true, run: () => removeById(c.id) },
    { label: 'Move left', icon: 'left' as const, disabled: idx <= 0, divide: true, run: () => move(-1) },
    { label: 'Move right', icon: 'chevron' as const, disabled: idx >= clips.value.length - 1, run: () => move(1) },
  ];
}

function onContext(event: MouseEvent, id: string) {
  pick(id);
  void contextMenu.value?.show(event, menuItemsFor(id));
}

function edgeTargets(): number[] {
  const out: number[] = [];
  let at = 0;
  for (const c of clips.value) {
    out.push(at);
    at += clipLength(c);
  }
  out.push(at);
  return out;
}

function jumpEdge(dir: 1 | -1) {
  const targets = edgeTargets();
  const cur = playhead.value;
  if (dir > 0) {
    const next = targets.find((t) => t > cur + 0.02);
    if (next !== undefined) seekPlayhead(next);
  } else {
    const prev = [...targets].reverse().find((t) => t < cur - 0.02);
    if (prev !== undefined) seekPlayhead(prev);
  }
}

function frameStep(dir: 1 | -1) {
  seekPlayhead(playhead.value + dir * (1 / 30));
}

function jog(dir: 1 | -1) {
  const el = player.value;
  if (!el) {
    seekPlayhead(playhead.value + dir * 1);
    return;
  }
  if (playing.value) {
    // J/L while playing: nudge speed-like by seeking
    seekPlayhead(playhead.value + dir * 2);
  } else {
    seekPlayhead(playhead.value + dir * 1);
  }
}

function onKey(event: KeyboardEvent) {
  const el = event.target as HTMLElement;
  const tag = el?.tagName?.toLowerCase();
  if (tag === 'input' || tag === 'textarea' || tag === 'select' || tag === 'button' || el?.isContentEditable) return;
  const action = keyAction(event.key, event.ctrlKey, event.metaKey, event.shiftKey);
  if (!action) return;
  event.preventDefault();
  switch (action) {
    case 'play':
      void togglePlay();
      break;
    case 'split':
      splitSelected();
      break;
    case 'delete':
      removeSelected();
      break;
    case 'undo':
      doUndo();
      break;
    case 'redo':
      doRedo();
      break;
    case 'frame-back':
      frameStep(-1);
      break;
    case 'frame-forward':
      frameStep(1);
      break;
    case 'jog-back':
      jog(-1);
      break;
    case 'jog-forward':
      jog(1);
      break;
    case 'prev-edge':
      jumpEdge(-1);
      break;
    case 'next-edge':
      jumpEdge(1);
      break;
  }
}
</script>

<template>
  <section class="film-view" data-studio="film" aria-label="Video editor" @dragover="dragOver" @drop="onDrop">
    <StudioHeader kind="document" name="Video editor" :state="totalLabel" :menus="menus">
      <template #actions>
        <ToolButton name="Undo" icon="undo" :disabled="!canUndo" @click="doUndo" />
        <ToolButton name="Redo" icon="redo" :disabled="!canRedo" @click="doRedo" />
      </template>
    </StudioHeader>

    <div class="row-tools" role="toolbar" aria-label="Video editor tools">
      <ToolRow>
        <ToolButton name="Add clips" icon="open" @click="void addClips()" />
        <ToolButton name="Add title" icon="text" @click="addTitleClip()" />
        <ToolButton name="Add music" icon="audio" @click="void addClips()" />
        <ToolButton name="Split" icon="split" :disabled="!selected" @click="splitSelected" />
        <ToolButton name="Duplicate" icon="copy" :disabled="!selected" @click="duplicateSelected" />
        <ToolButton name="Remove" icon="trash" :disabled="!selected" @click="removeSelected" />
        <ToolButton
          :name="playing ? 'Pause' : 'Play'"
          :icon="playing ? 'pause' : 'play'"
          :disabled="!current"
          @click="void togglePlay()"
        />
        <button type="button" class="btn quiet" :disabled="!current || !!busy" @click="void showExactly()">Show exactly</button>
        <button
          type="button"
          class="btn quiet"
          @click="
            showSubtitles = !showSubtitles;
            if (showSubtitles) showExport = false;
          "
        >
          Subtitles
        </button>
        <button type="button" class="btn primary" :disabled="!clips.length" @click="showExport = !showExport">Export</button>
      </ToolRow>
      <span v-if="busy === 'sample'" class="hint">Making a sample…</span>
      <span v-else-if="busy === 'light'" class="hint">Preparing…</span>
    </div>

    <p v-if="notice" class="note-info" role="status">{{ notice }}</p>
    <p v-if="problem" class="note-warn" role="status"><AppIcon name="warning" :size="16" /> {{ problem }}</p>

    <div class="work">
      <div class="stage" :class="{ 'stage-with-captions': showSubtitles }">
        <div class="player-wrap">
          <div v-if="!current" class="empty">
            <p class="muted">Add video clips to begin.</p>
            <button type="button" class="btn primary" @click="void addClips()">Add clips</button>
          </div>
          <template v-else>
            <div v-if="current.missing" class="empty">
              <p class="muted">
                <strong>{{ current.name }}</strong> is missing.
              </p>
              <p class="muted">The original file is not available. You can remove this clip from the project.</p>
              <button type="button" class="btn" @click="removeSelected">Remove clip</button>
            </div>
            <div v-else-if="failed" class="empty">
              <p class="muted">This player can’t show this video here.</p>
              <div class="row-gap">
                <button type="button" class="btn" :disabled="busy === 'light'" @click="void preparePreview()">
                  {{ busy === 'light' ? 'Preparing…' : 'Prepare a preview' }}
                </button>
                <button type="button" class="link" @click="void useMissing()">Mark as missing</button>
              </div>
            </div>
            <div v-else class="player-frame">
              <video
                ref="player"
                class="player"
                :src="playerSrc"
                controls
                playsinline
                preload="metadata"
                :style="overlayStyle"
                @loadedmetadata="onLoaded"
                @timeupdate="onTime"
                @pause="onPause"
                @play="playing = true"
                @ended="void nextClip()"
                @error="onError"
              />
              <div
                v-if="current.title"
                class="title-overlay"
                :class="[
                  `place-${current.titlePlace ?? 'center'}`,
                  `style-${current.titleStyle ?? 'plain'}`,
                  { draggable: selected?.id === current.id },
                ]"
                :style="{ left: (current.titleX ?? 50) + '%', top: (current.titleY ?? 50) + '%' }"
                @pointerdown="onTitleDown"
              >
                <span>{{ current.title }}</span>
              </div>
            </div>
          </template>
        </div>

        <SubtitleEditor
          v-if="showSubtitles"
          v-model:cues="captionCues"
          v-model:line-style="captionStyle"
          v-model:line-place="captionPlace"
          v-model:line-size="captionSize"
          :name="project?.name || 'subtitles'"
          :duration="current ? clipLength(current) : 0"
        />
        <div v-if="sample" class="sample">
          <div class="sample-head">
            <strong>Exact sample</strong>
            <button type="button" class="link" @click="releaseSample()">Close</button>
          </div>
          <p v-if="sampleFailed" class="muted">This player can’t show the sample.</p>
          <video
            v-else
            :src="sample.url"
            controls
            playsinline
            preload="metadata"
            class="sample-video"
            @error="sampleFailed = true"
          />
        </div>

        <section class="timeline" aria-label="Timeline">
          <div class="timeline-head">
            <div class="timeline-title">
              <strong>Timeline</strong>
              <span class="muted">{{ totalLabel }}</span>
            </div>
            <div class="zoom" aria-label="Zoom">
              <button type="button" class="btn quiet small" aria-label="Zoom out" @click="zoomBy(0.8)">−</button>
              <span class="muted zoom-label">{{ zoom }} px/s</span>
              <button type="button" class="btn quiet small" aria-label="Zoom in" @click="zoomBy(1.25)">+</button>
            </div>
          </div>

          <div v-if="!clips.length" class="timeline-empty muted">No clips yet. Add clips or drop them here.</div>

          <div v-else ref="timelineRef" class="timeline-scroll" @scroll="onLaneScroll">
            <div class="timeline-inner" :style="{ width: laneTotalPx + 96 + 'px' }">
              <div class="ruler" @pointerdown="onRulerDown">
                <div class="track-label">Time</div>
                <div class="ruler-lane">
                  <span
                    v-for="t in Math.max(1, Math.ceil(Math.max(total, 10)))"
                    :key="t"
                    class="tick"
                    :style="{ left: clipX(t - 1) + 'px' }"
                  >
                    {{ t - 1 }}s
                  </span>
                  <div class="playhead-mark" :style="{ left: clipX(playhead) + 'px' }" aria-hidden="true">
                    <span class="playhead-head"></span>
                  </div>
                </div>
              </div>

              <div ref="laneRef" class="tracks" role="list" aria-label="Timeline rows">
                <div v-for="row in rows" :key="row.kind" class="track-row" role="listitem">
                  <div class="track-label">
                    <span>{{ row.label }}</span>
                  </div>
                  <div class="track-lane" :data-kind="row.kind">
                    <div class="playhead-line" :style="{ left: clipX(playhead) + 'px' }" aria-hidden="true"></div>
                    <span v-if="row.kind === 'audio' && !(rowItems.get(row.kind) ?? []).length" class="track-empty"
                      >Add your own music.</span
                    >
                    <template v-for="item in rowItems.get(row.kind) ?? []" :key="item.clip.id">
                      <button
                        v-if="isVisible(item.at, item.len) && clips.indexOf(item.clip) > 0"
                        type="button"
                        class="trans-mark"
                        :class="{ selected: project.transitionFor === item.clip.id, on: item.clip.transition !== 'none' }"
                        :style="{ left: clipX(item.at) - 8 + 'px' }"
                        :aria-label="`Transition before ${item.clip.name}`"
                        :aria-pressed="project.transitionFor === item.clip.id"
                        @click.stop="pickTransition(item.clip.id)"
                      >
                        <span aria-hidden="true">◇</span>
                      </button>
                      <div
                        v-if="isVisible(item.at, item.len)"
                        class="clip-block"
                        :class="{
                          selected: item.clip.id === selected?.id && !project.transitionFor,
                          missing: item.clip.missing,
                          dragging: dragging?.id === item.clip.id,
                        }"
                        :style="{ left: clipX(item.at) + 'px', width: Math.max(24, clipX(item.len)) + 'px' }"
                        role="button"
                        tabindex="0"
                        :aria-label="`${item.clip.name}, ${row.label.toLowerCase()}, starts at ${writeTime(item.at)}, length ${writeTime(item.len)}`"
                        :aria-pressed="item.clip.id === selected?.id && !project.transitionFor"
                        @click="pick(item.clip.id)"
                        @dblclick="selectAndLoad(item.clip.id)"
                        @keydown.enter.prevent="selectAndLoad(item.clip.id)"
                        @pointerdown="onBlockDown($event, item.clip.id, 'move')"
                        @contextmenu="onContext($event, item.clip.id)"
                      >
                        <span
                          class="trim-handle left"
                          aria-label="Trim start"
                          role="slider"
                          tabindex="0"
                          :aria-valuenow="Math.round(item.clip.start * 10) / 10"
                          aria-valuemin="0"
                          :aria-valuemax="Math.round(clipEnd(item.clip) * 10) / 10"
                          @pointerdown.stop="onBlockDown($event, item.clip.id, 'trim-start')"
                          @keydown.left.prevent.stop="apply(trimClipStart(project, item.clip.id, item.clip.start - 0.1))"
                          @keydown.right.prevent.stop="apply(trimClipStart(project, item.clip.id, item.clip.start + 0.1))"
                        ></span>
                        <div class="clip-body">
                          <div class="clip-thumb" aria-hidden="true">
                            <div v-if="row.kind === 'video' || row.kind === 'picture'" class="thumb-frame">
                              <span class="thumb-icon">{{ row.kind === 'picture' ? '▣' : '▶' }}</span>
                            </div>
                            <div v-if="row.kind === 'audio' || row.kind === 'video'" class="wave" aria-hidden="true">
                              <span
                                v-for="n in 24"
                                :key="n"
                                class="bar"
                                :style="{ height: 20 + ((n * 37 + item.clip.name.length * 13) % 60) + '%' }"
                              ></span>
                            </div>
                          </div>
                          <div class="clip-meta">
                            <span class="clip-name">{{ item.clip.name }}</span>
                            <span class="clip-time">{{ writeTime(item.len) }}</span>
                          </div>
                        </div>
                        <span
                          class="trim-handle right"
                          aria-label="Trim end"
                          role="slider"
                          tabindex="0"
                          :aria-valuenow="Math.round(clipEnd(item.clip) * 10) / 10"
                          :aria-valuemin="Math.round(item.clip.start * 10) / 10"
                          :aria-valuemax="Math.round((item.clip.duration || clipEnd(item.clip)) * 10) / 10"
                          @pointerdown.stop="onBlockDown($event, item.clip.id, 'trim-end')"
                          @keydown.left.prevent.stop="apply(trimClipEnd(project, item.clip.id, clipEnd(item.clip) - 0.1))"
                          @keydown.right.prevent.stop="apply(trimClipEnd(project, item.clip.id, clipEnd(item.clip) + 0.1))"
                        ></span>
                      </div>
                    </template>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </section>
      </div>

      <SidePanel
        :title="
          panelKind === 'export'
            ? 'Export'
            : panelKind === 'transition'
              ? 'Transition'
              : panelKind === 'title'
                ? 'Title'
                : panelKind === 'sound'
                  ? 'Sound'
                  : 'Clip'
        "
        size="film"
      >
        <div v-if="panelKind === 'export'" class="panel-body">
          <p class="muted clip-file">Save this film as a new file.</p>
          <label class="field">
            <span class="label">Shape of the film</span>
            <select class="select" :value="filmShape" @change="filmShape = ($event.target as HTMLSelectElement).value as any">
              <option v-for="opt in shapeOptions" :key="opt[0]" :value="opt[0]">{{ opt[1] }}</option>
            </select>
          </label>
          <label class="field">
            <span class="label">Format</span>
            <select
              class="select"
              :value="exportFormat"
              @change="exportFormat = ($event.target as HTMLSelectElement).value as any"
            >
              <option v-for="opt in exportFormats" :key="opt[0]" :value="opt[0]">{{ opt[1] }}</option>
            </select>
          </label>
          <label class="field">
            <span class="label">Quality</span>
            <select
              class="select"
              :value="exportQuality"
              @change="exportQuality = ($event.target as HTMLSelectElement).value as any"
            >
              <option v-for="opt in qualityOptions" :key="opt[0]" :value="opt[0]">{{ opt[1] }}</option>
            </select>
          </label>
          <label class="field">
            <span class="label">Size limit (MB)</span>
            <input
              class="input"
              type="number"
              min="1"
              step="1"
              :value="sizeLimitMb ?? ''"
              placeholder="No limit"
              @change="
                sizeLimitMb = ($event.target as HTMLInputElement).value
                  ? Math.max(1, Number(($event.target as HTMLInputElement).value))
                  : null
              "
            />
            <span class="hint">Leave empty for no size limit.</span>
          </label>
          <div class="estimate" aria-live="polite">
            <p class="muted"><strong>Estimate:</strong> about {{ formatBytes(exportEstimate.bytes) }}</p>
            <p class="muted">Time: {{ writeTime(exportEstimate.seconds) }}</p>
            <p v-if="exportEstimate.limited" class="hint">The size limit is smaller than the usual size for this quality.</p>
          </div>
          <button
            type="button"
            class="btn primary"
            :disabled="exportStarting || exportRunning || !clips.length"
            @click="void startExport()"
          >
            {{ exportStarting ? 'Starting…' : exportRunning ? 'Exporting…' : 'Export film' }}
          </button>
          <p v-if="exportJob && exportState && !ended(exportState.state)" class="hint" role="status">
            {{ exportStatus }}<span v-if="exportTimeLeft"> · {{ exportTimeLeft }}</span
            >. It keeps going if you close this tab and appears in running jobs.
          </p>
          <ResultPanel v-if="exportJob" :job="exportJob" source="FilmView" @again="exportJob = ''" />
          <button type="button" class="btn" @click="showExport = false">Back to clips</button>
        </div>

        <div v-else-if="panelKind === 'transition' && transitionFor" class="panel-body">
          <p class="muted clip-file">Between “{{ clips[transitionFor.index - 1]?.name }}” and “{{ transitionFor.clip.name }}”</p>
          <label class="field">
            <span class="label">Transition</span>
            <select
              class="select"
              :value="transitionFor.clip.transition"
              @change="patch({ transition: ($event.target as HTMLSelectElement).value as Clip['transition'] })"
            >
              <option value="none">None</option>
              <option value="fade">Fade</option>
              <option value="slide">Slide</option>
            </select>
          </label>
          <label class="field">
            <span class="label">Length</span>
            <input
              class="input"
              type="number"
              min="0"
              max="5"
              step="0.1"
              :value="transitionFor.clip.transitionLength ?? 0.5"
              @change="setTransitionLength(($event.target as HTMLInputElement).value)"
            />
            <span class="hint">Seconds.</span>
          </label>
          <button type="button" class="btn" @click="applyTransitionToAll">Use this transition for all clips</button>
          <p class="hint">Shown as a preview in the page.</p>
        </div>

        <div v-else-if="panelKind === 'title' && selected" class="panel-body">
          <p class="muted clip-file">{{ selected.name }}</p>
          <label class="field">
            <span class="label">Words</span>
            <input
              class="input"
              type="text"
              :value="selected.title"
              placeholder="Title words"
              @input="patch({ title: ($event.target as HTMLInputElement).value })"
            />
          </label>
          <label class="field">
            <span class="label">Style</span>
            <select
              class="select"
              :value="selected.titleStyle ?? 'plain'"
              @change="patch({ titleStyle: ($event.target as HTMLSelectElement).value as Clip['titleStyle'] })"
            >
              <option value="plain">Plain</option>
              <option value="bold">Bold</option>
              <option value="card">Card</option>
            </select>
          </label>
          <label class="field">
            <span class="label">Place</span>
            <select
              class="select"
              :value="selected.titlePlace ?? 'center'"
              @change="setTitlePlace(($event.target as HTMLSelectElement).value)"
            >
              <option value="top">Top</option>
              <option value="center">Middle</option>
              <option value="bottom">Bottom</option>
            </select>
            <span class="hint">Drag the title on the player to place it.</span>
          </label>
          <div class="two">
            <label class="field">
              <span class="label">Start (s)</span>
              <input
                class="input"
                type="number"
                min="0"
                step="0.1"
                :value="selected.start"
                @change="setStart(($event.target as HTMLInputElement).value)"
              />
            </label>
            <label class="field">
              <span class="label">End (s)</span>
              <input
                class="input"
                type="number"
                min="0"
                step="0.1"
                :value="selected.end ?? ''"
                placeholder="End"
                @change="setEnd(($event.target as HTMLInputElement).value)"
              />
            </label>
          </div>
          <button type="button" class="btn danger-lite" @click="removeSelected">Remove title</button>
        </div>

        <div v-else-if="panelKind === 'sound' && selected" class="panel-body">
          <p class="muted clip-file">{{ selected.name }}</p>
          <label class="field">
            <span class="label">Volume</span>
            <input
              type="range"
              min="0"
              max="1"
              step="0.05"
              :value="selected.volume"
              @input="setVolume(($event.target as HTMLInputElement).value)"
            />
            <span class="muted num">{{ Math.round(selected.volume * 100) }}%</span>
          </label>
          <div class="two">
            <label class="field">
              <span class="label">Fade in (s)</span>
              <input
                class="input"
                type="number"
                min="0"
                max="60"
                step="0.1"
                :value="selected.fadeIn ?? 0"
                @change="setFadeIn(($event.target as HTMLInputElement).value)"
              />
            </label>
            <label class="field">
              <span class="label">Fade out (s)</span>
              <input
                class="input"
                type="number"
                min="0"
                max="60"
                step="0.1"
                :value="selected.fadeOut ?? 0"
                @change="setFadeOut(($event.target as HTMLInputElement).value)"
              />
            </label>
          </div>
          <label class="field field-check">
            <span class="label">Quieter while someone speaks</span>
            <input
              type="checkbox"
              :checked="selected.duck === true"
              @change="patch({ duck: ($event.target as HTMLInputElement).checked })"
            />
          </label>
          <div class="row-gap">
            <button type="button" class="btn" @click="move(-1)" :disabled="clips.indexOf(selected) <= 0">Move left</button>
            <button type="button" class="btn" @click="move(1)" :disabled="clips.indexOf(selected) >= clips.length - 1">
              Move right
            </button>
          </div>
          <button type="button" class="btn danger-lite" @click="removeSelected">Remove sound</button>
          <p v-if="!hasAudio" class="hint">Add your own music.</p>
        </div>

        <div v-else-if="panelKind === 'clip' && selected" class="panel-body">
          <p class="muted clip-file">{{ selected.name }}</p>
          <label class="field">
            <span class="label">Volume</span>
            <input
              type="range"
              min="0"
              max="1"
              step="0.05"
              :value="selected.volume"
              @input="setVolume(($event.target as HTMLInputElement).value)"
            />
            <span class="muted num">{{ Math.round(selected.volume * 100) }}%</span>
          </label>
          <label class="field">
            <span class="label">Speed</span>
            <input
              class="input"
              type="number"
              min="0.25"
              max="4"
              step="0.05"
              :value="selected.speed ?? 1"
              @change="setSpeed(($event.target as HTMLInputElement).value)"
            />
            <span class="hint">1 is normal speed.</span>
          </label>
          <label class="field">
            <span class="label">Look</span>
            <select
              class="select"
              :value="selected.tint"
              @change="patch({ tint: ($event.target as HTMLSelectElement).value as Clip['tint'] })"
            >
              <option value="none">Normal</option>
              <option value="warm">Warm</option>
              <option value="cool">Cool</option>
              <option value="mono">Black and white</option>
              <option value="sepia">Sepia</option>
            </select>
          </label>
          <label class="field">
            <span class="label">Brightness</span>
            <input
              type="range"
              min="-100"
              max="100"
              step="1"
              :value="selected.brightness ?? 0"
              @input="setBrightness(($event.target as HTMLInputElement).value)"
            />
            <span class="muted num">{{ selected.brightness ?? 0 }}</span>
          </label>
          <label class="field">
            <span class="label">Contrast</span>
            <input
              type="range"
              min="-100"
              max="100"
              step="1"
              :value="selected.contrast ?? 0"
              @input="setContrast(($event.target as HTMLInputElement).value)"
            />
            <span class="muted num">{{ selected.contrast ?? 0 }}</span>
          </label>
          <button type="button" class="btn" @click="applyLookToAll">Use this look for all clips</button>
          <label class="field">
            <span class="label">Crop</span>
            <select
              class="select"
              :value="selected.crop ?? 'none'"
              @change="patch({ crop: ($event.target as HTMLSelectElement).value as Clip['crop'] })"
            >
              <option value="none">Keep the shape</option>
              <option value="landscape">Wide · 16:9</option>
              <option value="portrait">Tall · 9:16</option>
              <option value="square">Square · 1:1</option>
              <option value="portrait45">Portrait · 4:5</option>
            </select>
          </label>
          <label class="field">
            <span class="label">Fit</span>
            <select
              class="select"
              :value="selected.fit ?? 'crop'"
              @change="patch({ fit: ($event.target as HTMLSelectElement).value as Clip['fit'] })"
            >
              <option value="crop">Cut off the sides</option>
              <option value="blur">Whole picture on a blurred background</option>
              <option value="bars">Whole picture with black bars</option>
            </select>
          </label>
          <label v-if="(selected.fit ?? 'crop') === 'crop'" class="field">
            <span class="label">Place of the cut</span>
            <select
              class="select"
              :value="selected.cropPosition ?? 'center'"
              @change="patch({ cropPosition: ($event.target as HTMLSelectElement).value as Clip['cropPosition'] })"
            >
              <option value="center">Centre</option>
              <option value="top">Top</option>
              <option value="bottom">Bottom</option>
              <option value="left">Left</option>
              <option value="right">Right</option>
            </select>
          </label>
          <div class="two">
            <label class="field">
              <span class="label">Start (s)</span>
              <input
                class="input"
                type="number"
                min="0"
                step="0.1"
                :value="selected.start"
                @change="setStart(($event.target as HTMLInputElement).value)"
              />
            </label>
            <label class="field">
              <span class="label">End (s)</span>
              <input
                class="input"
                type="number"
                min="0"
                step="0.1"
                :value="selected.end ?? ''"
                placeholder="End"
                @change="setEnd(($event.target as HTMLInputElement).value)"
              />
            </label>
          </div>
          <label class="field field-check">
            <span class="label">Steady shaky video</span>
            <input
              type="checkbox"
              :checked="selected.deshake === true"
              @change="patch({ deshake: ($event.target as HTMLInputElement).checked })"
            />
          </label>
          <div class="row-gap">
            <button type="button" class="btn" @click="move(-1)" :disabled="clips.indexOf(selected) <= 0">Move left</button>
            <button type="button" class="btn" @click="move(1)" :disabled="clips.indexOf(selected) >= clips.length - 1">
              Move right
            </button>
          </div>
          <button type="button" class="btn danger-lite" @click="removeSelected">Remove clip</button>
          <p class="hint">The project is saved by itself on this computer.</p>
        </div>

        <div v-else class="panel-body">
          <p class="muted">Select a clip to change it.</p>
          <p class="hint">Add your own music.</p>
        </div>
      </SidePanel>
    </div>

    <ContextMenu ref="contextMenu" label="Clip" />
  </section>
</template>

<style scoped>
.film-view {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}
.row-tools {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 16px 10px;
  flex-wrap: wrap;
}
.work {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 300px;
  gap: 12px;
  padding: 0 16px 16px;
  min-height: 0;
  flex: 1;
}
.stage {
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.stage.stage-with-captions {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  align-items: start;
}
.stage.stage-with-captions .sample {
  grid-column: 1 / -1;
}
@media (max-width: 1100px) {
  .stage.stage-with-captions {
    grid-template-columns: 1fr;
  }
}
.player-wrap {
  min-height: 260px;
  border: 1px solid var(--line);
  border-radius: var(--radius);
  background: var(--paper);
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}
.player-frame {
  position: relative;
  width: 100%;
  height: 100%;
  min-height: 260px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: #111;
}
.player {
  width: 100%;
  max-height: 420px;
  background: #111;
}
.title-overlay {
  position: absolute;
  transform: translate(-50%, -50%);
  display: flex;
  justify-content: center;
  pointer-events: none;
  max-width: 80%;
}
.title-overlay.draggable {
  pointer-events: auto;
  cursor: grab;
  touch-action: none;
}
.title-overlay span {
  background: rgba(0, 0, 0, 0.55);
  color: #fff;
  padding: 8px 14px;
  border-radius: 6px;
  font-size: 20px;
  text-align: center;
}
.title-overlay.style-bold span {
  font-weight: 700;
  font-size: 24px;
}
.title-overlay.style-card span {
  background: rgba(255, 255, 255, 0.92);
  color: #111;
  border: 1px solid rgba(0, 0, 0, 0.12);
}
.empty {
  padding: 24px;
  text-align: center;
  display: flex;
  flex-direction: column;
  gap: 10px;
  align-items: center;
}
.row-gap {
  display: flex;
  gap: 8px;
  align-items: center;
  flex-wrap: wrap;
}
.sample {
  border: 1px solid var(--line);
  border-radius: var(--radius);
  padding: 10px;
  background: var(--paper);
}
.sample-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 8px;
}
.sample-video {
  width: 100%;
  max-height: 220px;
  background: #111;
}
.timeline {
  border: 1px solid var(--line);
  border-radius: var(--radius);
  background: var(--paper);
  min-width: 0;
}
.timeline-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
  border-bottom: 1px solid var(--line);
}
.timeline-title {
  display: flex;
  gap: 10px;
  align-items: baseline;
}
.zoom {
  display: flex;
  align-items: center;
  gap: 8px;
}
.zoom-label {
  min-width: 56px;
  text-align: center;
  font-size: 12px;
}
.btn.small {
  min-width: 28px;
  padding: 4px 8px;
}
.timeline-empty {
  padding: 18px 12px;
}
.timeline-scroll {
  overflow: auto;
  max-height: 320px;
}
.timeline-inner {
  min-width: 100%;
  position: relative;
}
.ruler {
  display: flex;
  min-height: 28px;
  border-bottom: 1px solid var(--line);
  position: sticky;
  top: 0;
  background: var(--paper);
  z-index: 2;
  cursor: pointer;
}
.ruler-lane {
  position: relative;
  flex: 1;
  min-width: 0;
}
.tick {
  position: absolute;
  top: 6px;
  font-size: 11px;
  color: var(--ink-muted);
  padding-left: 4px;
  border-left: 1px solid var(--line);
  height: 16px;
  white-space: nowrap;
}
.playhead-mark {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 0;
  border-left: 2px solid var(--accent);
  z-index: 3;
}
.playhead-head {
  position: absolute;
  top: 0;
  left: -5px;
  width: 10px;
  height: 10px;
  background: var(--accent);
  border-radius: 0 0 2px 2px;
}
.tracks {
  display: flex;
  flex-direction: column;
}
.track-row {
  display: flex;
  min-height: 64px;
  border-bottom: 1px solid var(--line);
}
.track-row:last-child {
  border-bottom: 0;
}
.track-label {
  width: 96px;
  flex: none;
  padding: 10px 10px;
  font-size: 12px;
  color: var(--ink-muted);
  border-right: 1px solid var(--line);
  background: var(--paper);
  display: flex;
  align-items: flex-start;
}
.track-lane {
  position: relative;
  flex: 1;
  min-width: 0;
  min-height: 64px;
  background: var(--paper-2, var(--paper));
}
.playhead-line {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 0;
  border-left: 2px solid var(--accent);
  z-index: 2;
  pointer-events: none;
}
.track-empty {
  position: absolute;
  left: 12px;
  top: 50%;
  transform: translateY(-50%);
  font-size: 12px;
  color: var(--ink-muted);
  pointer-events: none;
}
.trans-mark {
  position: absolute;
  top: 2px;
  width: 16px;
  height: 16px;
  border: 1px solid var(--line);
  border-radius: 3px;
  background: var(--paper, #fff);
  color: var(--ink-muted);
  font-size: 9px;
  line-height: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  cursor: pointer;
  z-index: 3;
}
.trans-mark.on {
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 40%, var(--line));
}
.trans-mark.selected {
  border-color: var(--accent);
  box-shadow: 0 0 0 1px var(--accent);
  color: var(--accent);
}
.clip-block {
  position: absolute;
  top: 8px;
  bottom: 8px;
  border: 1px solid var(--line-strong, var(--line));
  border-radius: 6px;
  background: var(--surface, var(--paper));
  display: flex;
  align-items: stretch;
  overflow: hidden;
  cursor: grab;
  min-width: 24px;
  user-select: none;
}
.clip-block.selected {
  border-color: var(--accent);
  box-shadow: 0 0 0 1px var(--accent);
  z-index: 1;
}
.clip-block.missing {
  opacity: 0.65;
}
.clip-block:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.clip-block.dragging {
  cursor: grabbing;
}
.trim-handle {
  width: 10px;
  flex: none;
  background: color-mix(in srgb, var(--accent) 12%, transparent);
  cursor: ew-resize;
  position: relative;
}
.trim-handle:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
.trim-handle.left {
  border-right: 1px solid var(--line);
}
.trim-handle.right {
  border-left: 1px solid var(--line);
}
.clip-body {
  flex: 1;
  min-width: 0;
  padding: 4px 6px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.clip-thumb {
  display: flex;
  align-items: center;
  gap: 6px;
  min-height: 18px;
}
.thumb-frame {
  width: 26px;
  height: 18px;
  border-radius: 3px;
  background: var(--paper-3, #ddd);
  color: var(--ink-muted);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 10px;
  flex: none;
}
.wave {
  display: flex;
  align-items: flex-end;
  gap: 1px;
  height: 18px;
  flex: 1;
  min-width: 0;
  overflow: hidden;
}
.bar {
  width: 3px;
  min-height: 2px;
  background: color-mix(in srgb, var(--accent) 45%, var(--line));
  border-radius: 1px;
  flex: none;
}
.clip-meta {
  display: flex;
  gap: 8px;
  min-width: 0;
  align-items: baseline;
}
.clip-name {
  font-size: 12px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}
.clip-time {
  font-size: 11px;
  color: var(--ink-muted);
  flex: none;
}
.panel-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.clip-file {
  word-break: break-word;
}
.field {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.label {
  font-size: 12px;
  color: var(--ink-muted);
}
.two {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.note-info,
.note-warn {
  margin: 0 16px 10px;
  padding: 8px 10px;
  border-radius: 6px;
  font-size: 13px;
}
.note-info {
  background: var(--paper-2, #f5f5f5);
  color: var(--ink-muted);
}
.note-warn {
  background: #fff7e6;
  color: #7a4a00;
  display: flex;
  gap: 8px;
  align-items: flex-start;
}
@media (max-width: 1100px) {
  .work {
    grid-template-columns: 1fr;
  }
}
@media (prefers-reduced-motion: reduce) {
  .clip-block {
    transition: none;
  }
}
</style>
