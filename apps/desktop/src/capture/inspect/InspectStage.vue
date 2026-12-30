<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Operation } from '@/bindings/Operation';
import type { Point } from '@/bindings/Point';
import AreaDraw from '@/components/AreaDraw.vue';
import { call, draw } from '@/lib/bridge';
import { colourAt, distance, textOf, type Colour, type Sink } from '@/lib/capture';
import { exportOnce } from '@/lib/candidate';
import { explain } from '@/lib/format';
import { unsure } from '@/lib/review';
import { dropJob, finished, identify, notify, openFiles, rememberLanguages, report, settings, track } from '@/lib/store';
import type { CaptureTakes } from '../takes';

const props = defineProps<{
  sink: Sink;
  takes: CaptureTakes;
  exportFormat: 'png' | 'jpeg' | 'webp';
  exportQuality: number;
  files?: OpenedFile[];
}>();
const emit = defineEmits<{ inspect: [] }>();
const sink = props.sink;
const takes = props.takes;
let gone = false;

/* ── Inspect & annotate mode ── */

interface Shown {
  file: OpenedFile;
  session: string;
  full: [number, number];
  width: number;
  data: Uint8ClampedArray;
  take?: string;
}
const picture = shallowRef<Shown | null>(null);
const pictureSaved = ref(false);
const opening = ref(false);
const problem = ref('');
const canvas = useTemplateRef<HTMLCanvasElement>('canvas');
const closeSession = (session: string) => void call('close', { session }).catch(() => undefined);

function forgetPicture(dropTake = true) {
  const p = picture.value;
  if (!p) return;
  closeSession(p.session);
  if (dropTake && p.take && !takes.handed.has(p.take)) {
    const idx = takes.sessionTakes.findIndex((t) => t.take === p.take);
    if (idx >= 0) takes.sessionTakes.splice(idx, 1);
    void sink.drop(p.take).catch(() => undefined);
  }
  picture.value = null;
  problem.value = '';
  clearTools();
}

async function show(file: OpenedFile, take?: string, alreadySaved = false) {
  opening.value = true;
  problem.value = '';
  try {
    const known = await identify(file);
    if (known.error) {
      const x = explain(known.error);
      problem.value = `${known.name}: ${x.title}. ${x.next}`;
      return;
    }
    if (known.info?.type !== 'image') {
      problem.value = `${known.name} is not a picture.`;
      return;
    }
    const { session } = await call('open', { handle: known.handle });
    let pixels;
    try {
      pixels = await draw('preview', { session, steps: [], max: 4096, extras: [] });
    } catch (e) {
      closeSession(session);
      throw e;
    }
    if (gone) return closeSession(session);
    // Switching preview keeps previous unsaved takes alive in the Recent captures tray!
    forgetPicture(false);
    pictureSaved.value = alreadySaved;
    picture.value = { file: known, session, full: pixels.full, width: pixels.width, data: pixels.data, take };
    if (take) {
      const item = takes.sessionTakes.find((t) => t.take === take);
      if (item) {
        item.width = pixels.full[0];
        item.height = pixels.full[1];
      }
    }
    await nextTick();
    const c = canvas.value;
    if (c) {
      c.width = pixels.width;
      c.height = pixels.height;
      c.getContext('2d')?.putImageData(new ImageData(pixels.data, pixels.width, pixels.height), 0, 0);
    }
  } catch (e) {
    report(e);
  } finally {
    opening.value = false;
  }
}

async function pick() {
  try {
    const file = (await call('pickFiles', { many: false, kinds: ['image'] }))[0];
    if (file) {
      await show(file);
      emit('inspect');
    }
  } catch (e) {
    report(e);
  }
}

async function pasteFromClipboard() {
  try {
    const files = await call('pasteImage');
    if (files[0]) {
      await show(files[0]);
      emit('inspect');
    } else {
      notify('No picture on clipboard', 'Copy a picture first, then paste it here.');
    }
  } catch (e) {
    report(e);
  }
}

async function edit(targetMode: 'mark' | 'crop') {
  const p = picture.value;
  if (!p) return;
  if (p.take) takes.handed.add(p.take);
  await openFiles([p.file], targetMode);
}

async function savePictureFormatted() {
  const p = picture.value;
  if (!p) return;
  if (props.exportFormat === 'png' && p.take) {
    await takes.saveTake(p.take);
    return;
  }
  const stem = p.file.name.replace(/(.)\.[^.]{1,8}$/, '$1');
  const ext = props.exportFormat === 'jpeg' ? 'jpg' : props.exportFormat;
  const encode: Operation =
    props.exportFormat === 'png'
      ? { op: 'encode', format: 'png' }
      : { op: 'encode', format: props.exportFormat, quality: props.exportQuality };
  const saved = await exportOnce(
    p.file.handle,
    [{ op: 'orient', mode: 'auto' }, { op: 'metadata', policy: 'remove-personal' }, encode],
    `${stem}.${ext}`,
  );
  if (saved && p.take) {
    pictureSaved.value = true;
    const item = takes.sessionTakes.find((t) => t.take === p.take);
    if (item && item.status !== 'partial') item.status = 'saved';
  }
}

/* ── Area crop / copy / annotate ── */

const area = ref<Area | null>(null);
const cutting = ref(false);
const areaSteps = (a: Area): Operation[] => [
  { op: 'orient', mode: 'auto' },
  { op: 'crop', x: a.x, y: a.y, width: a.w, height: a.h },
  { op: 'metadata', policy: 'remove-personal' },
  { op: 'encode', format: 'png' },
];
const areaName = (name: string) => `${name.replace(/(.)\.[^.]{1,8}$/, '$1')}-area.png`;

async function saveArea() {
  const p = picture.value;
  if (!p || !area.value || cutting.value) return;
  cutting.value = true;
  await exportOnce(p.file.handle, areaSteps(area.value), areaName(p.file.name));
  cutting.value = false;
}

async function copyArea() {
  const p = picture.value;
  if (!p || !area.value || cutting.value) return;
  cutting.value = true;
  let job = '';
  try {
    job = await call('start', {
      request: {
        schema: 1,
        inputs: [{ handle: p.file.handle, revision: '' }],
        steps: areaSteps(area.value),
        pattern: areaName(p.file.name).replace(/[{}]/g, ''),
        resource: settings.resource,
      },
    });
    await track(job);
    const item = (await finished(job)).items[0];
    const output = item?.outputs[0];
    if (output) {
      await call('copyOutput', { handle: output.handle, file: false });
      notify('Copied', 'Selected area copied to the clipboard.');
    } else if (item?.error) {
      report(item.error);
    }
  } catch (e) {
    report(e);
  } finally {
    if (job) void dropJob(job);
    cutting.value = false;
  }
}

async function annotateArea() {
  const p = picture.value;
  if (!p || !area.value || cutting.value) return;
  cutting.value = true;
  let job = '';
  try {
    job = await call('start', {
      request: {
        schema: 1,
        inputs: [{ handle: p.file.handle, revision: '' }],
        steps: areaSteps(area.value),
        pattern: areaName(p.file.name).replace(/[{}]/g, ''),
        resource: settings.resource,
      },
    });
    await track(job);
    const item = (await finished(job)).items[0];
    const output = item?.outputs[0];
    if (output) await openFiles([await call('useOutput', { handle: output.handle, keep: true })], 'mark');
    else if (item?.error) report(item.error);
  } catch (e) {
    report(e);
  } finally {
    if (job) void dropJob(job);
    cutting.value = false;
  }
}

/* ── Colour and distance ── */

const tool = ref<'colour' | 'measure' | 'area'>('colour');
const pointer = ref<Point | null>(null);
const picked = ref<Colour | null>(null);
const marks = ref<Point[]>([]);
const measured = computed(() => (marks.value.length === 2 ? distance(marks.value[0]!, marks.value[1]!) : null));

function place(at: Point) {
  const p = picture.value;
  if (!p || tool.value === 'area') return;
  pointer.value = at;
  if (tool.value === 'measure') {
    marks.value = marks.value.length === 1 ? [marks.value[0]!, at] : [at];
    return;
  }
  const k = p.width / p.full[0];
  picked.value = colourAt(p.data, p.width, Math.floor(at.x * k), Math.floor(at.y * k));
}

function clicked(e: MouseEvent) {
  const p = picture.value;
  const r = canvas.value?.getBoundingClientRect();
  if (!p || !r?.width || !r.height) return;
  const clamp = (v: number, size: number) => Math.min(size - 1, Math.max(0, Math.floor(v * size)));
  place({ x: clamp((e.clientX - r.left) / r.width, p.full[0]), y: clamp((e.clientY - r.top) / r.height, p.full[1]) });
}

function key(e: KeyboardEvent) {
  const p = picture.value;
  if (!p) return;
  const by = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
  const at = pointer.value ?? { x: Math.floor(p.full[0] / 2), y: Math.floor(p.full[1] / 2) };
  if (by) {
    const n = e.shiftKey ? 10 : 1;
    pointer.value = {
      x: Math.min(p.full[0] - 1, Math.max(0, at.x + by[0]! * n)),
      y: Math.min(p.full[1] - 1, Math.max(0, at.y + by[1]! * n)),
    };
  } else if (e.key === 'Enter' || e.key === ' ') place(at);
  else return;
  e.preventDefault();
}

async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    notify('Copied', text.length > 80 ? `${text.slice(0, 80)}…` : text);
  } catch {
    notify('Not copied', 'The system did not allow it. Select the text and copy it.', 'error');
  }
}

/* ── OCR ── */

const languages = ref([...settings.ocrLanguages]);
const reading = ref(false);
const words = ref<string | null>(null);
const doubtful = ref(0);
let turn = 0;

async function read() {
  const p = picture.value;
  if (!p || reading.value || !languages.value.length) return;
  const mine = ++turn;
  reading.value = true;
  words.value = null;
  try {
    const page = await call('recognise', {
      handle: p.file.handle,
      page: 0,
      languages: languages.value,
      profile: settings.ocrProfile,
      detect: true,
    });
    void rememberLanguages({ languages: languages.value, profile: settings.ocrProfile });
    if (mine !== turn) return;
    words.value = textOf(page);
    doubtful.value = page.words.filter(unsure).length;
  } catch (e) {
    if (mine === turn) report(e);
  } finally {
    if (mine === turn) reading.value = false;
  }
}

function clearTools() {
  turn++;
  reading.value = false;
  words.value = null;
  pointer.value = null;
  picked.value = null;
  marks.value = [];
  area.value = null;
}

watch(tool, () => {
  marks.value = [];
  if (tool.value === 'area') pointer.value = null;
});

function middle([w, h]: [number, number]): Area {
  return {
    x: Math.round(w / 4),
    y: Math.round(h / 4),
    w: Math.max(1, Math.round(w / 2)),
    h: Math.max(1, Math.round(h / 2)),
  };
}

const inspect = reactive({
  picture,
  opening,
  problem,
  tool,
  pointer,
  picked,
  marks,
  measured,
  area,
  cutting,
  languages,
  reading,
  words,
  doubtful,
  pick,
  pasteFromClipboard,
  edit,
  forgetPicture,
  savePictureFormatted,
  copyText,
  read,
  saveArea,
  copyArea,
  annotateArea,
  middle,
});

onBeforeUnmount(() => {
  gone = true;
  forgetPicture(false);
});

if (props.files?.[0]) void show(props.files[0]);

defineExpose({
  inspect,
  show,
  picture,
  pictureSaved,
  forgetTake(take: string) {
    if (picture.value?.take === take) forgetPicture(false);
  },
  markSaved(take: string) {
    if (picture.value?.take === take) pictureSaved.value = true;
  },
  canvasFor(take: string) {
    return picture.value?.take === take ? canvas.value : null;
  },
});
</script>

<template>
  <div class="board" data-testid="picture-section">
    <p v-if="problem" class="note bad" role="alert">{{ problem }}</p>
    <div v-if="picture" class="stage scroll">
      <div
        class="frame"
        tabindex="0"
        role="application"
        aria-label="The picture. Arrow keys move the pointer and Enter picks"
        data-testid="picture-frame"
        @click="clicked"
        @keydown="key"
      >
        <canvas ref="canvas" />
        <svg :viewBox="`0 0 ${picture.full[0]} ${picture.full[1]}`" preserveAspectRatio="none" aria-hidden="true">
          <line
            v-if="marks.length === 2"
            :x1="marks[0]!.x + 0.5"
            :y1="marks[0]!.y + 0.5"
            :x2="marks[1]!.x + 0.5"
            :y2="marks[1]!.y + 0.5"
          />
          <path
            v-for="(m, i) in [...marks, ...(pointer ? [pointer] : [])]"
            :key="i"
            :d="`M${m.x + 0.5} ${m.y + 0.5}h0`"
            class="spot"
          />
        </svg>
        <AreaDraw v-if="tool === 'area'" v-model="area" :size="picture.full" label="Area of the picture" />
      </div>
    </div>
    <div v-else class="stage-card empty-stage">
      <h3>Inspect &amp; annotate a picture</h3>
      <p class="muted">
        {{
          opening
            ? 'Opening…'
            : 'Take a screenshot, open a picture, or paste from your clipboard to annotate, redact, measure or read text.'
        }}
      </p>
      <div class="row">
        <button type="button" class="btn primary" @click="pick">Open a picture…</button>
        <button type="button" class="btn" @click="pasteFromClipboard">Paste from clipboard</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.stage-card {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 20px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.empty-stage {
  max-width: 560px;
}
.stage-card h3 {
  margin: 0;
  font-size: 16px;
}
.fill,
.board {
  flex: 1;
  min-height: 0;
}
.board {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.stage {
  flex: 1;
  min-height: 0;
  background: var(--stage);
  border-radius: var(--r);
  padding: 12px;
}
.frame {
  position: relative;
  width: fit-content;
  max-width: 100%;
  margin: auto;
  cursor: crosshair;
  outline: none;
}
.frame:focus-visible {
  box-shadow: 0 0 0 2px var(--focus);
}
.frame canvas {
  display: block;
  max-width: 100%;
  height: auto;
}
.frame svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
.frame svg line {
  stroke: var(--action);
  stroke-width: 1.5;
  vector-effect: non-scaling-stroke;
}
.frame svg .spot {
  stroke: var(--action);
  stroke-width: 8;
  stroke-linecap: round;
  vector-effect: non-scaling-stroke;
}
</style>
