<script setup lang="ts">
/** Edit one picture: every change is a setting over the untouched original, previewed live. */
import { computed, nextTick, onUnmounted, reactive, ref, shallowRef, toRaw, useTemplateRef, watch } from 'vue';
import type { ImageFormat } from '@/bindings/ImageFormat';
import type { Operation } from '@/bindings/Operation';
import type { ImageInfo } from '@/bindings/ImageInfo';
import type { Area } from '@/bindings/Area';
import type { Point } from '@/bindings/Point';
import type { ResizeMode } from '@/bindings/ResizeMode';
import type { ScanLook } from '@/bindings/ScanLook';
import type { ShapeKind } from '@/bindings/ShapeKind';
import ImageLayers from '@/components/ImageLayers.vue';
import AnchorPicker from '@/components/AnchorPicker.vue';
import AppIcon from '@/components/AppIcon.vue';
import AreaBox from '@/components/AreaBox.vue';
import NextSteps from '@/components/NextSteps.vue';
import CopyResult from '@/components/CopyResult.vue';
import CurveEditor from '@/components/CurveEditor.vue';
import CornerBox from '@/components/CornerBox.vue';
import ColourField from '@/components/ColourField.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import NumberInput from '@/components/NumberInput.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import SizeLimit from '@/components/SizeLimit.vue';
import SliderField from '@/components/SliderField.vue';
import StudioCompare from '@/components/StudioCompare.vue';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import ZoomStage from '@/components/ZoomStage.vue';
import { call, draw } from '@/lib/bridge';
import { useCandidate } from '@/lib/candidate';
import { bytes, change, explain, note } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import {
  HISTORY_BYTES,
  commitHistory,
  createHistory,
  jumpHistory,
  listHistory,
  redoHistory,
  resetHistory,
  undoHistory,
  type HistoryState,
  type HistoryStepView,
} from '@/lib/imageHistory';
import { hasMarks, recrop, transform } from '@/lib/imageGeometry';
import { arrange, layers, layout, translate, type Layout, type Item } from '@/lib/imageLayers';
import { histogram, suggestion } from '@/lib/imageTone';
import type { OpenedFile } from '@/bindings/OpenedFile';
import StudioProject from '@/components/StudioProject.vue';
import { packPicture, unpackPicture } from '@/lib/imageDraft';
import { unkeptSays, useRecovery } from '@/lib/recovery';
import { hint, useShortcuts, useVisible } from '@/lib/shortcuts';
import {
  handoff,
  identify,
  imageEdits,
  notify,
  recoveredPictures,
  report,
  saveSettings,
  settings,
  showBatch,
  type Tab,
} from '@/lib/store';
import * as studio from '@/lib/studio';
import type { Panel, SizeUnit, Studio } from '@/lib/studio';
const props = defineProps<{ tab: Extract<Tab, { kind: 'document' }> }>();
const info = props.tab.session.info as ImageInfo & { type: 'image' },
  session = props.tab.session.session;
const panels: { id: Panel; label: string; icon: IconName }[] = [
  { id: 'adjust', label: 'Adjust', icon: 'sliders' },
  { id: 'crop', label: 'Crop', icon: 'crop' },
  { id: 'rotate', label: 'Rotate', icon: 'rotate' },
  { id: 'resize', label: 'Resize', icon: 'resize' },
  { id: 'cutout', label: 'Background', icon: 'cutout' },
  { id: 'mark', label: 'Annotate', icon: 'stamp' },
  { id: 'export', label: 'Export', icon: 'convert' },
  { id: 'page', label: 'Scan', icon: 'scan' },
];
const panel = ref<Panel>(panels.find((p) => p.id === props.tab.mode)?.id ?? 'resize');
watch(
  () => props.tab.mode,
  (mode) => {
    const next = panels.find((p) => p.id === mode);
    if (next && panel.value !== next.id) panel.value = next.id;
  },
);
watch(panel, (id) => {
  if (props.tab.mode !== id) props.tab.mode = id;
});
const s = reactive<Studio>(studio.fresh(info.format, info.alpha));
if (info.format === 'svg') s.format = 'png';

// History: whole settings, one entry per pause in editing.
const plain = () => JSON.parse(JSON.stringify(toRaw(s))) as Studio;
const history = shallowRef<HistoryState>(createHistory(plain()));
const first = history.value.current.snapshot;
const snapshot = computed(() => JSON.stringify(s));
const changed = computed(() => snapshot.value !== first);
// Resetting a recovered scan restores its pixels, not a saved file.
const needsCopy = props.tab.session.dirty;
let keptProject: string | undefined;
function markKept() {
  keptProject = snapshot.value;
  props.tab.session.dirty = false;
  keepSoon();
}
const past = computed(() => history.value.past);
const future = computed(() => history.value.future);
const historySteps = computed(() => listHistory(history.value));
const historyIndex = computed(() => history.value.past.length);
const historyOpen = ref(false);
const historyButton = useTemplateRef<HTMLButtonElement>('historyButton');
const historyMenu = useTemplateRef<HTMLElement>('historyMenu');
const historyListId = `image-history-${props.tab.id}`;
const historyButtonLabel = computed(() =>
  historySteps.value.length > 1 ? `Edit history, step ${historyIndex.value + 1} of ${historySteps.value.length}` : 'Edit history',
);
let settle = 0,
  quiet = false;
let savedCopy: { settings: string; handle: string } | undefined;
imageEdits.set(props.tab.id, {
  saved: () =>
    savedCopy && savedCopy.settings === snapshot.value && ready.value && output.value?.handle === savedCopy.handle
      ? savedCopy.handle
      : undefined,
  changed: () => changed.value,
  showExport: () => {
    comparing.value = false;
    panel.value = 'export';
  },
});
// The settings are kept until they are saved or undone, so a crash loses nothing.
const {
  unkept,
  touch: keepSoon,
  cameFrom,
} = useRecovery(() => {
  if (!changed.value || snapshot.value === keptProject || snapshot.value === savedCopy?.settings) return { session, work: null };
  const work = () => {
    const kept = packPicture(toRaw(s));
    return kept && { kind: 'picture' as const, ...kept };
  };
  return { session, work };
});
function openEdits(data: string, extras: OpenedFile[]) {
  const restored = unpackPicture(data, extras, info, 'project');
  if (!restored) return false;
  if (2 * (snapshot.value.length + JSON.stringify(restored).length) > HISTORY_BYTES) return 'tooLarge';
  commit();
  picked.value = -1;
  Object.assign(s, restored);
  commit();
  return true;
}
function commit() {
  clearTimeout(settle);
  const res = commitHistory(history.value, plain());
  if (res.changed) history.value = res.history;
}
function restore(text: string) {
  clearTimeout(settle);
  quiet = true;
  Object.assign(s, JSON.parse(text) as Studio);
  picked.value = -1;
}
function applyStep(result: ReturnType<typeof jumpHistory>) {
  if (result.snapshot === null) return;
  history.value = result.history;
  restore(result.snapshot);
}
function undo() {
  commit();
  applyStep(undoHistory(history.value));
}
function redo() {
  // A fresh edit can still be waiting for the end of the slider gesture.
  commit();
  applyStep(redoHistory(history.value));
}
function reset() {
  commit();
  applyStep(resetHistory(history.value, first));
}
function jumpTo(index: number) {
  commit();
  applyStep(jumpHistory(history.value, index));
}
function stepAriaLabel(step: HistoryStepView) {
  const pos = `Step ${step.index + 1} of ${historySteps.value.length}: ${step.label}`;
  if (step.state === 'current') return `${pos} (current)`;
  if (step.state === 'future') return `${pos} (undone)`;
  return pos;
}
function toggleHistory() {
  if (historyOpen.value) {
    closeHistory(false);
    return;
  }
  commit();
  historyOpen.value = true;
  void nextTick(() => {
    const active = historyMenu.value?.querySelector<HTMLButtonElement>('[aria-current="step"]');
    active?.scrollIntoView?.({ block: 'nearest' });
    active?.focus();
  });
}
function closeHistory(refocus = false) {
  historyOpen.value = false;
  if (refocus) void nextTick(() => historyButton.value?.focus());
}
function leaveHistory(e: FocusEvent) {
  const host = e.currentTarget as HTMLElement | null;
  if (!host?.contains(e.relatedTarget as Node | null)) historyOpen.value = false;
}
function moveHistoryFocus(e: KeyboardEvent) {
  const items = [...(historyMenu.value?.querySelectorAll<HTMLButtonElement>('.history-step') ?? [])];
  if (!items.length) return;
  const i = items.indexOf(document.activeElement as HTMLButtonElement);
  let next = -1;
  if (e.key === 'ArrowDown') next = i < 0 ? 0 : (i + 1) % items.length;
  else if (e.key === 'ArrowUp') next = i < 0 ? items.length - 1 : (i - 1 + items.length) % items.length;
  else if (e.key === 'Home') next = 0;
  else if (e.key === 'End') next = items.length - 1;
  else return;
  e.preventDefault();
  items[next]?.focus();
}
function outsideHistory(e: PointerEvent) {
  const wrap = historyButton.value?.parentElement;
  if (wrap && !wrap.contains(e.target as Node | null)) historyOpen.value = false;
}
watch(historyOpen, (open) => {
  if (open) window.addEventListener('pointerdown', outsideHistory, true);
  else window.removeEventListener('pointerdown', outsideHistory, true);
});

const back = recoveredPictures.get(props.tab.id);
if (back) {
  recoveredPictures.delete(props.tab.id);
  Object.assign(s, back.settings);
  commit();
  const now = history.value;
  history.value = { ...now, current: { ...now.current, label: 'Recovered changes' } };
  props.tab.session.dirty = true;
  cameFrom(back.id);
}

/** Pages of one file can differ in size. */
const whole = computed(() => info.pageSizes[s.page] ?? [info.width, info.height]);
const dims = computed(() => {
  const [w, h] = whole.value as [number, number],
    r = studio.turned(w, h, s),
    g = studio.flat(w, h, s),
    c = studio.cropped(w, h, s),
    o = studio.output(w, h, s);
  return { r, g, c, o };
});
const steps = computed(() => studio.operations(s));
/** Corners are being placed, so the whole photo is shown. */
const placing = ref(!s.sheet),
  aiming = computed(() => panel.value === 'page' && !!s.sheet && placing.value && !hasMarks(s));
/** The finished file is shown beside the picture before it was packed. */
const comparing = ref(false);
const visible = useVisible(),
  picked = ref(-1),
  marking = ref<'hide' | 'shape' | 'text' | 'picture'>('hide');
const conflict = computed(() => studio.limitConflict(s));
const {
  output,
  error,
  working,
  saving,
  touch,
  save,
  ready: rendered,
} = useCandidate(
  () =>
    conflict.value ? null : { file: props.tab.file, steps: plainSteps(), pattern: studio.pattern(s), extras: studio.extras(s) },
  600,
);
watch(conflict, (invalid) => {
  if (invalid) comparing.value = false;
});
const tooLarge = computed(() => !!s.limit && !!output.value && !working.value && output.value.facts.bytes > s.limit);
const ready = computed(() => rendered.value && !conflict.value && !tooLarge.value);
const encodedSteps = computed(() => JSON.stringify(steps.value));
const plainSteps = () => JSON.parse(encodedSteps.value) as typeof steps.value;
const extraKeys = computed(() => JSON.stringify(studio.extras(s).map((f) => [f.handle, f.revision])));

// Live preview: one request at a time, always finishing with the newest settings.
const canvas = useTemplateRef<HTMLCanvasElement>('canvas'),
  stage = useTemplateRef<InstanceType<typeof ZoomStage>>('stage');
const zoom = ref(1),
  shown = shallowRef<[number, number]>([info.width, info.height]);
const bins = shallowRef<number[]>([]);
const peak = computed(() => Math.max(1, ...bins.value));
const histHeight = (n: number) => 46 * Math.sqrt(n / peak.value);
const enhanced = shallowRef<ReturnType<typeof suggestion>>(null);
const strength = ref(75);
const split = ref(false),
  divider = ref(50);
const before = useTemplateRef<HTMLCanvasElement>('before');
function enhance(amount: number) {
  if (waitingForFrame.value) return;
  if (!enhanced.value) {
    commit();
    enhanced.value = suggestion(bins.value, s.adjust);
  }
  if (!enhanced.value) return;
  strength.value = amount;
  Object.assign(s.adjust, enhanced.value(amount));
}
watch(
  () => [s.adjust.exposure, s.adjust.contrast, s.adjust.vibrance],
  () => {
    const current = enhanced.value?.(strength.value);
    if (
      current &&
      (current.exposure !== s.adjust.exposure || current.vibrance !== s.adjust.vibrance || current.contrast !== s.adjust.contrast)
    )
      enhanced.value = null;
  },
);
const wantedSteps = () => {
  // The brush works on the untouched picture, where its strokes stay in place.
  if (panel.value === 'cutout') return studio.base(s);
  return [
    ...studio.geometry(s),
    ...(aiming.value ? [] : studio.sheet(s)),
    ...(panel.value === 'crop' || panel.value === 'page' ? [] : studio.crop(s)),
    // Cleaning is judged on the page alone; the table around it would only distract.
    ...(aiming.value ? [] : studio.adjusted(s)),
    ...(panel.value === 'crop' || panel.value === 'page' ? [] : studio.marks(s)),
    ...(panel.value === 'resize' || panel.value === 'export' ? studio.resizing(s) : []),
  ];
};
const wantedSize = (): [number, number] => {
  const d = dims.value;
  if (panel.value === 'cutout') return whole.value as [number, number];
  if (aiming.value) return d.r;
  if (panel.value === 'crop' || panel.value === 'page') return d.g;
  return panel.value === 'resize' || panel.value === 'export' ? d.o : d.c;
};
const detail = computed(() => {
  const need = Math.max(...shown.value) * zoom.value * Math.min(2, devicePixelRatio);
  return [1024, 1600, 2560, 4096].find((n) => n >= need) ?? 4096;
});
let drawing = false,
  again = false,
  alive = true,
  generation = 0,
  soon = 0;
const previewFault = ref('');
let baseline = '',
  shownKey = '';
const guideKey = computed(() =>
  JSON.stringify([
    s.page,
    s.turn,
    s.straighten,
    s.flipH,
    s.flipV,
    aiming.value ? null : s.sheet,
    panel.value === 'crop' || panel.value === 'page' ? null : s.crop,
    panel.value,
  ]),
);
const renderedGuide = ref('');
const waitingForFrame = computed(() => renderedGuide.value !== guideKey.value);

async function preview() {
  if (!alive || !visible.value || comparing.value) return;
  if (drawing) {
    again = true;
    return;
  }
  drawing = true;
  do {
    again = false;
    const size = wantedSize(),
      revision = generation;
    const current = () => alive && visible.value && !comparing.value && revision === generation;
    const drawSteps = (steps: string) =>
      draw('preview', {
        session,
        steps: JSON.parse(steps),
        max: detail.value,
        extras: studio.extras(s).map((f) => f.handle),
      });
    try {
      const steps = wantedSteps(),
        serialized = JSON.stringify(steps);
      const key = detail.value + ':' + extraKeys.value + ':' + serialized;
      if (shownKey !== key) {
        const p = await drawSteps(serialized);
        const c = canvas.value;
        if (!current() || !c) continue;
        c.width = p.width;
        c.height = p.height;
        c.getContext('2d')?.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
        bins.value = histogram(p.data);
        shownKey = key;
      }
      if (!current()) continue;
      shown.value = size;
      renderedGuide.value = guideKey.value;
      previewFault.value = '';
      // A split only needs a new baseline when the geometry, source or overlays change.
      if (split.value && before.value) {
        const original = steps.filter((o) => o.op !== 'adjust' && o.op !== 'clean-page');
        const key = JSON.stringify([original, detail.value, studio.extras(s).map((f) => [f.handle, f.revision])]);
        if (baseline !== key) {
          const left = await drawSteps(JSON.stringify(original));
          if (!current() || !before.value) continue;
          before.value.width = left.width;
          before.value.height = left.height;
          before.value.getContext('2d')?.putImageData(new ImageData(left.data, left.width, left.height), 0, 0);
          baseline = key;
        }
      }
    } catch (e) {
      if (current())
        previewFault.value = explain((e as { info?: Parameters<typeof explain>[0] }).info ?? { code: 'workerCrashed' }).title;
    }
  } while (again && alive && visible.value && !comparing.value);
  drawing = false;
}
const later = () => {
  generation++;
  if (soon) return;
  soon = window.setTimeout(() => {
    soon = 0;
    void preview();
  }, 48);
};
watch(snapshot, () => {
  if (quiet) quiet = false;
  else {
    clearTimeout(settle);
    settle = window.setTimeout(commit, 450);
  }
  props.tab.session.dirty =
    (needsCopy || changed.value) && snapshot.value !== savedCopy?.settings && snapshot.value !== keptProject;
  later();
  keepSoon();
});
// Layer locking and grouping change project data without changing exported pixels.
watch([encodedSteps, extraKeys, conflict], touch);
watch([panel, detail, visible, aiming, split, comparing], later);
watch(split, () => {
  baseline = '';
});
watch(
  panel,
  () => {
    picked.value = -1;
    split.value = false;
    enhanced.value = null;
    comparing.value = false;
  },
  { flush: 'sync' },
);
void preview();
touch();
onUnmounted(() => {
  imageEdits.delete(props.tab.id);
  alive = false;
  clearTimeout(soon);
  clearTimeout(settle);
  window.removeEventListener('pointerdown', outsideHistory, true);
});

// Resize
const unit = ref<SizeUnit>('px'),
  ppi = computed(() => s.ppi ?? info.ppi ?? 300);
const field = (axis: 'w' | 'h') =>
  computed<number | null>({
    get: () => {
      const i = axis === 'w' ? 0 : 1,
        px = s.size?.[axis] ?? dims.value.c[i]!;
      return Math.round(studio.fromPx(px, unit.value, ppi.value, dims.value.c[i]!) * 100) / 100;
    },
    set: (v) => {
      if (!v || v <= 0) return;
      const [cw, ch] = dims.value.c,
        whole = axis === 'w' ? cw : ch,
        px = Math.min(65000, studio.toPx(v, unit.value, ppi.value, whole)),
        old = s.size ?? { w: cw, h: ch };
      s.size = s.locked
        ? axis === 'w'
          ? { w: px, h: Math.max(1, Math.round((px * ch) / cw)) }
          : { w: Math.max(1, Math.round((px * cw) / ch)), h: px }
        : { ...old, [axis]: px };
      if (unit.value !== 'px' && unit.value !== '%') s.ppi ??= ppi.value;
    },
  });
const width = field('w'),
  height = field('h');
function lock() {
  s.locked = !s.locked;
  if (s.locked && s.size) {
    const [cw, ch] = dims.value.c;
    s.mode = 'fit';
    s.size = { w: s.size.w, h: Math.max(1, Math.round((s.size.w * ch) / cw)) };
  } else if (!s.locked && s.mode === 'fit') s.mode = 'cover';
}
const presets: { name: string; w: number; h: number; ppi?: number; limit?: number }[] = [
  { name: 'ID photo upload, 600 × 600 px JPG under 200 KB', w: 600, h: 600, limit: 199_999 },
  { name: 'ID photo, 600 × 600 px', w: 600, h: 600 },
  { name: 'Passport, 35 × 45 mm at 300 PPI', w: 413, h: 531, ppi: 300 },
  { name: 'Passport, 2 × 2 in at 300 PPI', w: 600, h: 600, ppi: 300 },
  { name: 'Full HD, 1920 × 1080', w: 1920, h: 1080 },
  { name: 'Square post, 1080 × 1080', w: 1080, h: 1080 },
  { name: 'Tall post, 1080 × 1350', w: 1080, h: 1350 },
];
function preset(e: Event) {
  const el = e.target as HTMLSelectElement,
    p = presets[Number(el.value)];
  el.value = '';
  if (!p) return;
  Object.assign(s, { locked: false, size: { w: p.w, h: p.h }, mode: 'cover', ppi: p.ppi ?? s.ppi });
  if (p.limit) demand({ format: 'jpeg', maxBytes: p.limit, policy: 'remove-personal', background: '#ffffff' });
  unit.value = 'px';
}
/** What the place that takes the picture asks for besides its size. */
function demand(x: Pick<(typeof settings.sizes)[number], 'format' | 'maxBytes' | 'policy' | 'background' | 'lossless'>) {
  if (!x.format) return;
  const lossless = x.format === 'webp' && !!x.lossless;
  Object.assign(s, {
    format: x.format,
    lossless,
    limit: lossless ? null : (x.maxBytes ?? null),
    background: x.background ?? s.background,
    policy: x.policy ?? s.policy,
  });
}
function setFormat(format: ImageFormat) {
  if (s.format === format) return;
  s.format = format;
  s.lossless = false;
}
function setLossless(on: boolean) {
  s.lossless = on;
}
const fits: { value: ResizeMode; label: string; text: string }[] = [
  { value: 'cover', label: 'Fill and crop', text: 'Trims what doesn’t fit' },
  { value: 'pad', label: 'Add borders', text: 'Keeps the whole picture' },
  { value: 'fit', label: 'Fit inside', text: 'One side may be smaller' },
  { value: 'stretch', label: 'Stretch', text: 'Changes the proportions' },
];
const mismatch = computed(() => {
  if (!s.size) return false;
  const [a, b] = dims.value.c;
  return Math.abs(s.size.w / s.size.h / (a / b) - 1) > 0.005;
});
const larger = computed(() => dims.value.o[0] > dims.value.c[0] || dims.value.o[1] > dims.value.c[1]);

// Crop
const ratios: [string, string, number][] = [
  ['free', 'Free', 0],
  ['original', 'Original', -1],
  ['1', '1:1', 1],
  ['0.8', '4:5', 0.8],
  ['1.5', '3:2', 1.5],
  ['1.7778', '16:9', 16 / 9],
  ['0.7778', '35:45 mm', 35 / 45],
];
const ratio = ref('free'),
  held = computed(() => {
    const r = ratios.find((x) => x[0] === ratio.value)?.[2] ?? 0;
    return r < 0 ? dims.value.g[0] / dims.value.g[1] : r;
  });
const box = computed<Area>(() => s.crop ?? { x: 0, y: 0, w: dims.value.g[0], h: dims.value.g[1] });
const cropBlocked = ref(false);
const setCrop = (a: Area) => {
  const [W, H] = dims.value.g,
    c = studio.clamp(a, W, H);
  cropBlocked.value = !recrop(s, W, H, c.w === W && c.h === H ? null : c);
  if (cropBlocked.value) ratio.value = 'free';
};
watch(ratio, () => {
  const k = held.value;
  if (!k) return;
  const [W, H] = dims.value.g,
    w = Math.min(W, H * k);
  setCrop({ x: (W - w) / 2, y: (H - w / k) / 2, w, h: w / k });
});
function side(axis: 'w' | 'h', v: number | null) {
  if (!v || v < 1) return;
  const a = { ...box.value, [axis]: v };
  if (held.value) {
    if (axis === 'w') a.h = v / held.value;
    else a.w = v * held.value;
  }
  // Too large for the picture: shrink both sides together so the shape stays.
  const [W, H] = dims.value.g,
    k = held.value ? Math.min(1, W / a.w, H / a.h) : 1;
  setCrop({ ...a, w: a.w * k, h: a.h * k });
}

// Saved sizes
const naming = ref<string | null>(null),
  everything = ref(true);
async function keepSize() {
  const name = naming.value?.trim(),
    [w, h] = s.size ? [s.size.w, s.size.h] : dims.value.o;
  if (!name || (everything.value && conflict.value)) return;
  await saveSettings({
    sizes: [
      ...settings.sizes.filter((x) => x.name !== name),
      {
        name,
        width: w,
        height: h,
        ppi: s.ppi ?? undefined,
        mode: s.mode,
        anchor: s.anchor,
        background: s.background,
        ...(everything.value
          ? {
              format: s.format,
              lossless: s.lossless || undefined,
              maxBytes: s.lossless ? undefined : (s.limit ?? undefined),
              policy: s.policy,
            }
          : {}),
      },
    ],
  });
  naming.value = null;
}
const forgetSize = (name: string) => saveSettings({ sizes: settings.sizes.filter((x) => x.name !== name) });
function useSize(x: (typeof settings.sizes)[number]) {
  Object.assign(s, {
    locked: false,
    size: { w: x.width, h: x.height },
    mode: x.mode,
    anchor: x.anchor,
    ppi: x.ppi ?? s.ppi,
    background: x.background ?? s.background,
  });
  demand(x);
  unit.value = 'px';
}
const asks = (x: (typeof settings.sizes)[number]) =>
  [
    `${x.width} × ${x.height}`,
    formats.find(([f]) => f === x.format)?.[1],
    x.lossless && 'Lossless',
    x.maxBytes && `up to ${bytes(x.maxBytes)}`,
  ]
    .filter(Boolean)
    .join(', ');
/** Where a head belongs, as fractions of the height: highest crown, lowest crown, highest chin, lowest chin. */
const heads = { none: null, passport: [0.04, 0.13, 0.75, 0.93], square: [0.08, 0.22, 0.66, 0.84] } as const;
const head = ref<keyof typeof heads>('none');

// Page
const page = computed({
  get: () => s.page,
  set: (n: number) => {
    if (s.cutout?.strokes.length) return;
    placed(() => {
      s.page = n;
      s.size = null;
    });
  },
});

// Background
const fills: [studio.Cutout['fill'], string][] = [
  ['clear', 'None'],
  ['colour', 'Colour'],
  ['gradient', 'Gradient'],
  ['blur', 'Blur'],
  ['picture', 'Picture'],
];
const brush = reactive({ keep: false, width: 0.06 });
async function choosePicture() {
  const f = (await call('pickFiles', { many: false, kinds: ['image'] }))[0];
  if (!f) return null;
  const o = await identify(f);
  if (o.error) {
    const x = explain(o.error);
    notify(x.title, x.next, 'error');
    return null;
  }
  return o;
}
async function chooseBackdrop() {
  const f = await choosePicture().catch(report);
  if (f && s.cutout) Object.assign(s.cutout, { fill: 'picture', picture: f });
}
const picture = computed(() => (marking.value === 'picture' && picked.value > 0 ? s.pictures[picked.value - 1] : s.logo));
function addPicture(photo: studio.Logo) {
  if (!s.logo) {
    s.logo = photo;
    picked.value = 0;
  } else if (s.pictures.length < 6) picked.value = s.pictures.push(photo);
  else return notify('Seven pictures are already placed', 'Remove a picture to add another.');
  arrange(s);
}
async function chooseLogo(add = false) {
  const prior = add ? null : picture.value;
  const f = await choosePicture().catch(report);
  if (!f) return;
  if (prior && !prior.layer?.locked) prior.file = f;
  else if (!prior) addPicture({ x: 0.5, y: 0.5, width: 0.35, opacity: 1, angle: 0, tile: false, file: f });
}
function stroke(e: PointerEvent) {
  if (!s.cutout || e.button !== 0 || e.isPrimary === false) return;
  commit();
  const cutout = s.cutout;
  const el = e.currentTarget as HTMLElement,
    r = el.getBoundingClientRect(),
    at = (m: PointerEvent): Point => ({ x: (m.clientX - r.left) / r.width, y: (m.clientY - r.top) / r.height });
  trace.value = [at(e)];
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    if (m.pointerId === e.pointerId) trace.value.push(at(m));
  };
  const up = (event: PointerEvent) => {
    if (event.pointerId !== e.pointerId) return;
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    if (event.type === 'pointerup' && s.cutout === cutout && trace.value.length) {
      cutout.strokes.push({ ...brush, points: trace.value });
      commit();
    }
    trace.value = [];
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}

// Colour picker and pixel grid
const picking = ref(false),
  /** The colour that is picked next is the one of the wall. */
  aimWall = ref(false),
  seen = ref<{ x: number; y: number; hex: string } | null>(null);
watch(picking, (on) => {
  if (!on) aimWall.value = false;
});
function pickWall() {
  aimWall.value = true;
  picking.value = true;
}
function look(e: PointerEvent) {
  const c = canvas.value;
  if (!c) return;
  const r = c.getBoundingClientRect(),
    fx = (e.clientX - r.left) / r.width,
    fy = (e.clientY - r.top) / r.height;
  if (fx < 0 || fy < 0 || fx >= 1 || fy >= 1) return;
  const d = c.getContext('2d')?.getImageData(Math.floor(fx * c.width), Math.floor(fy * c.height), 1, 1).data;
  if (d)
    seen.value = {
      x: Math.floor(fx * shown.value[0]),
      y: Math.floor(fy * shown.value[1]),
      hex: d[3] ? `#${[d[0]!, d[1]!, d[2]!].map((v) => v.toString(16).padStart(2, '0')).join('')}` : 'transparent',
    };
}
/** The chosen colour goes where colours are set now, and to the clipboard. */
function take() {
  const c = seen.value?.hex;
  if (!c?.startsWith('#') || locked.value) return;
  picking.value = false;
  if (panel.value === 'mark' && label.value) label.value.colour = c;
  else if (panel.value === 'mark') restyle({ colour: c });
  else if (panel.value === 'cutout' && s.cutout?.wall && aimWall.value) {
    s.cutout.wall.colour = c;
    aimWall.value = false;
  } else if (panel.value === 'cutout' && s.cutout) Object.assign(s.cutout, { fill: 'colour', colour: c });
  else s.background = c;
  void navigator.clipboard?.writeText(c).catch(() => null);
  notify(`Colour ${c}`, 'It is now the colour of this panel, and was copied.');
}

// Tone curves
const tones = {
  curve: ['All', 'var(--ink)'],
  curveRed: ['Red', '#d92d20'],
  curveGreen: ['Green', '#1a8f4b'],
  curveBlue: ['Blue', '#2f6fde'],
} as const;
const tone = ref<keyof typeof tones>('curve');

// Page replacement and perspective correction do not have a safe rectangular mapping.
function placed(change: () => void, sheet: Point[] | null = null) {
  if (hasMarks(s)) {
    notify(
      'Keep the marks in place',
      'Change the page or straighten before adding layers and covers. You can still rotate and flip.',
    );
    return false;
  }
  const had = (!!s.crop && !s.straighten) || (!!s.sheet && !sheet);
  change();
  s.sheet = sheet;
  s.crop = sheet ? null : studio.inscribed(whole.value[0]!, whole.value[1]!, s);
  if (had) notify('The crop was reset', 'The page boundary changed. Undo restores the previous crop.');
  if (s.size && s.locked) {
    const [cw, ch] = dims.value.c;
    s.size.h = Math.max(1, Math.round((s.size.w * ch) / cw));
  }
  return true;
}
function turn(direction: keyof typeof studio.moved) {
  commit();
  if (!transform(s, whole.value[0]!, whole.value[1]!, direction)) {
    notify('Could not move all layers safely', 'Your crop and marks are unchanged.');
    return;
  }
  ratio.value = 'free';
  cropBlocked.value = false;
  commit();
}
const quarter = (right: boolean) => turn(right ? 'right' : 'left');
const mirror = (axis: 'h' | 'v') => turn(axis);
const straighten = computed({
  get: () => s.straighten,
  set: (v: number) =>
    placed(() => {
      s.straighten = v;
    }),
});

// Scan
const finding = ref(false),
  unsure = ref(false);
async function findPage() {
  finding.value = true;
  unsure.value = false;
  try {
    // Corners are found on the untouched picture, then follow the turning done so far.
    const q = await call('findPage', { session });
    unsure.value = !q;
    let c = q ?? [
      { x: 0.1, y: 0.1 },
      { x: 0.9, y: 0.1 },
      { x: 0.9, y: 0.9 },
      { x: 0.1, y: 0.9 },
    ];
    for (let n = s.turn; n; n -= 90) c = studio.moved.right(c);
    if (s.flipH) c = studio.moved.h(c);
    if (s.flipV) c = studio.moved.v(c);
    if (
      placed(() => {
        s.straighten = 0;
      }, c)
    )
      placing.value = true;
  } catch (e) {
    report(e);
  } finally {
    finding.value = false;
  }
}
/** Moving a corner changes the straightened size, so a crop made earlier no longer fits. */
const corner = (q: Point[]) => {
  if (hasMarks(s)) return;
  s.sheet = q;
  s.crop = null;
};
const looks: { value: ScanLook; label: string }[] = [
  { value: 'keep', label: 'Off' },
  { value: 'colour', label: 'Colour' },
  { value: 'grey', label: 'Grey' },
  { value: 'black-white', label: 'B&W' },
];

// Marks
const shapeKinds: { value: ShapeKind; label: string; icon: IconName }[] = [
  { value: 'arrow', label: 'Arrow', icon: 'arrow' },
  { value: 'line', label: 'Line', icon: 'line' },
  { value: 'rectangle', label: 'Box', icon: 'rect' },
  { value: 'ellipse', label: 'Circle', icon: 'ellipse' },
  { value: 'polyline', label: 'Pen', icon: 'ink' },
];
const pencil = reactive({ kind: 'arrow' as ShapeKind, colour: '#d92d20', width: 0.008, opacity: 1, filled: false }),
  trace = ref<Point[]>([]);
const shape = computed(() => (marking.value === 'shape' ? s.shapes[picked.value] : undefined));
/** Settings belong to the chosen shape, or to the next one when none is chosen. */
const restyle = (v: Partial<Pick<studio.Shape, 'colour' | 'width' | 'opacity'>>) => {
  Object.assign(pencil, v);
  if (!shape.value) return;
  Object.assign(shape.value, v);
  if (shape.value.fill) shape.value.fill = shape.value.colour;
};
const ink = computed(() => shape.value ?? pencil);
const filled = computed({
  get: () => (shape.value ? !!shape.value.fill : pencil.filled),
  set: (v: boolean) => {
    pencil.filled = v;
    if (shape.value) shape.value.fill = v ? shape.value.colour : null;
  },
});
const canFill = computed(() => ['rectangle', 'ellipse'].includes((shape.value ?? pencil).kind));
const shapeBox = (p: studio.Shape): Area => {
  const [W, H] = shown.value,
    m = (p.width * Math.min(W, H)) / 2;
  let x = Infinity,
    y = Infinity,
    r = -Infinity,
    b = -Infinity;
  for (const q of p.points) {
    x = Math.min(x, q.x * W);
    y = Math.min(y, q.y * H);
    r = Math.max(r, q.x * W);
    b = Math.max(b, q.y * H);
  }
  return { x: x - m, y: y - m, w: r - x + 2 * m, h: b - y + 2 * m };
};
function moveShape(p: studio.Shape, a: Area) {
  const o = shapeBox(p),
    [W, H] = shown.value;
  const dx = snapped((a.x + a.w / 2) / W) - (o.x + o.w / 2) / W;
  const dy = snapped((a.y + a.h / 2) / H) - (o.y + o.h / 2) / H;
  translate(rows.value, p, dx, dy);
}
const tracePath = computed(() =>
  trace.value.map((p, i) => `${i ? 'L' : 'M'}${p.x * shown.value[0] * zoom.value} ${p.y * shown.value[1] * zoom.value}`).join(''),
);
function sketch(e: PointerEvent) {
  commit();
  const el = e.currentTarget as HTMLElement,
    r = el.getBoundingClientRect(),
    at = (m: PointerEvent): Point => ({
      x: Math.min(1, Math.max(0, (m.clientX - r.left) / r.width)),
      y: Math.min(1, Math.max(0, (m.clientY - r.top) / r.height)),
    });
  trace.value = [at(e)];
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    if (m.pointerId !== e.pointerId) return;
    if (pencil.kind === 'polyline') trace.value.push(at(m));
    else trace.value = [trace.value[0]!, at(m)];
  };
  const up = (event: PointerEvent) => {
    if (event.pointerId !== e.pointerId) return;
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    const p = trace.value,
      [a, b] = [p[0]!, p.at(-1)!];
    trace.value = [];
    if (event.type !== 'pointerup') return;
    picked.value = -1;
    if (p.length < 2 || (pencil.kind !== 'polyline' && Math.hypot((a.x - b.x) * r.width, (a.y - b.y) * r.height) < 5)) return;
    if (p.length > 20000) {
      notify('This line is too long', 'Draw it in shorter strokes.');
      return;
    }
    addShape(p);
    commit();
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
function addShape(points: Point[]) {
  const { kind, colour, width, opacity } = pencil;
  s.shapes.push({ kind, points, colour, width, opacity, fill: pencil.filled && canFill.value ? colour : null });
  arrange(s);
  picked.value = s.shapes.length - 1;
}
/** The same shape without a pointer: placed in the middle, then moved with the arrow keys. */
const placeShape = () => {
  picked.value = -1;
  addShape([
    { x: 0.35, y: 0.6 },
    { x: 0.65, y: 0.4 },
  ]);
};
function mark(e: PointerEvent) {
  if (locked.value || e.isPrimary === false) return;
  if (marking.value === 'shape' && e.button === 0 && e.target === e.currentTarget) sketch(e);
  if (marking.value !== 'hide' || e.button !== 0 || e.target !== e.currentTarget) return;
  commit();
  const el = e.currentTarget as HTMLElement,
    r = el.getBoundingClientRect(),
    at = (m: PointerEvent) => [(m.clientX - r.left) / zoom.value, (m.clientY - r.top) / zoom.value] as const,
    [x0, y0] = at(e),
    [W, H] = shown.value;
  const draft = ref<Area | null>(null);
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    if (m.pointerId !== e.pointerId) return;
    const [x, y] = at(m),
      l = Math.max(0, Math.min(x, x0)),
      t = Math.max(0, Math.min(y, y0));
    draft.value = { x: l, y: t, w: Math.min(W, Math.max(x, x0)) - l, h: Math.min(H, Math.max(y, y0)) - t };
    ghost.value = draft.value;
  };
  const up = (event: PointerEvent) => {
    if (event.pointerId !== e.pointerId) return;
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    ghost.value = null;
    if (event.type !== 'pointerup') return;
    const d = draft.value;
    if (d && d.w > 3 && d.h > 3) {
      s.hide.areas.push(studio.clamp(d, W, H));
      picked.value = s.hide.areas.length - 1;
      commit();
    } else picked.value = -1;
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}
const ghost = ref<Area | null>(null);
function addArea() {
  const [w, h] = dims.value.c;
  s.hide.areas.push(studio.clamp({ x: w * 0.35, y: h * 0.4, w: w * 0.3, h: h * 0.2 }, w, h));
  picked.value = s.hide.areas.length - 1;
}
function addText(tile = false) {
  s.labels.push({
    text: tile ? 'Draft' : 'Your text',
    x: 0.5,
    y: tile ? 0.5 : 0.85,
    size: tile ? 0.07 : 0.09,
    colour: '#ffffff',
    opacity: tile ? 0.35 : 1,
    angle: tile ? 30 : 0,
    tile,
    bold: !tile,
  });
  arrange(s);
  picked.value = s.labels.length - 1;
}
// Text is stored as fractions of the picture, centred on its point, so it fits any size in a batch.
const pen = document.createElement('canvas').getContext('2d');
const labelBox = (l: studio.Label): Area => {
  const [W, H] = shown.value,
    px = l.size * H,
    lines = l.text.split('\n');
  if (pen) pen.font = `${l.bold ? 700 : 400} 100px "Liberation Sans", Arial, sans-serif`;
  const w = Math.max(px, ...lines.map((t) => ((pen?.measureText(t).width ?? t.length * 56) * px) / 100)),
    h = lines.length * px * 1.2;
  return { x: l.x * W - w / 2, y: l.y * H - h / 2, w, h };
};
const moveLabel = (l: studio.Label, a: Area) => {
  translate(rows.value, l, snapped((a.x + a.w / 2) / shown.value[0]) - l.x, snapped((a.y + a.h / 2) / shown.value[1]) - l.y);
};
const logoBox = computed<Area>(() => {
  const l = picture.value,
    [W, H] = shown.value,
    i = l?.file.info;
  if (!l) return { x: 0, y: 0, w: 1, h: 1 };
  const w = l.width * W,
    h = i?.type === 'image' ? (w * i.height) / i.width : w;
  return { x: l.x * W - w / 2, y: l.y * H - h / 2, w, h };
});
const moveLogo = (a: Area) => {
  const photo = picture.value;
  if (photo)
    translate(
      rows.value,
      photo,
      snapped((a.x + a.w / 2) / shown.value[0]) - photo.x,
      snapped((a.y + a.h / 2) / shown.value[1]) - photo.y,
    );
};
/** The area the face guides belong to, in hundredths of what is shown. */
const headBox = computed(() => {
  const [W, H] = shown.value;
  if (panel.value !== 'crop') return { x: 0, y: 0, w: 100, h: 100 };
  const b = box.value;
  return { x: (b.x / W) * 100, y: (b.y / H) * 100, w: (b.w / W) * 100, h: (b.h / H) * 100 };
});
const label = computed(() => (marking.value === 'text' ? s.labels[picked.value] : undefined));
const openLayers = ref(true),
  guides = ref(false),
  snap = ref(false);
const inspector = useTemplateRef<HTMLElement>('inspector');
const rail = panels.filter((p) => ['adjust', 'mark', 'page'].includes(p.id));
const topTools = panels.filter((p) => !rail.includes(p));
const tools = [
  { value: 'text', label: 'Text', icon: 'text' },
  { value: 'shape', label: 'Shapes', icon: 'rect' },
  { value: 'picture', label: 'Picture', icon: 'image' },
  { value: 'hide', label: 'Hide', icon: 'shield' },
] as const;
const rows = computed(() => layers(s).reverse());
const selected = computed(() =>
  panel.value === 'mark'
    ? rows.value.find(
        (r) => r.kind === marking.value && r.index === (r.kind === 'picture' ? Math.max(0, picked.value) : picked.value),
      )
    : undefined,
);
const locked = computed(() => !!selected.value?.item.layer?.locked);
function markTool(kind: typeof marking.value, index = -1) {
  comparing.value = false;
  panel.value = 'mark';
  marking.value = kind;
  picked.value = index;
  if (inspector.value) inspector.value.scrollTop = 0;
}
function layerEdit(row: Item, op: 'hidden' | 'locked' | 'up' | 'down' | 'duplicate') {
  commit();
  arrange(s, row, op === 'up' ? 1 : op === 'down' ? -1 : 0);
  if (op === 'hidden' || op === 'locked') {
    const layer = row.item.layer!;
    layer[op] = !layer[op];
  } else if (op === 'duplicate') {
    markTool(row.kind);
    const copy = <T extends studio.Shape | studio.Label | studio.Logo>(item: T): T => {
      const next = JSON.parse(JSON.stringify(item)) as T;
      delete next.layer;
      return next;
    };
    if (row.kind === 'text') picked.value = s.labels.push(copy(row.item)) - 1;
    else if (row.kind === 'shape') picked.value = s.shapes.push(copy(row.item)) - 1;
    else addPicture(copy(row.item));
    arrange(s);
  }
  commit();
}
function organise(selection: Item[], operation: Layout) {
  commit();
  if (!layout(s, selection, operation))
    notify('Could not arrange the selection', 'Choose unlocked layers inside the picture. Ungroup grouped layers first.');
  commit();
}
const position = computed(() => {
  const row = selected.value;
  if (!row || row.kind === 'shape' || row.item.tile || row.item.layer?.hidden) return null;
  return row.item;
});
function locate(axis: 'x' | 'y', value: number | null) {
  if (!position.value || value === null || locked.value) return;
  const delta = value / dims.value.c[axis === 'x' ? 0 : 1] - position.value[axis];
  translate(rows.value, position.value, axis === 'x' ? delta : 0, axis === 'y' ? delta : 0);
}
const snapped = (n: number) => (snap.value && Math.abs(n - 0.5) < 0.018 ? 0.5 : n);
function removeMark() {
  if (panel.value !== 'mark' || locked.value) return;
  if (marking.value === 'picture') {
    if (picked.value <= 0) s.logo = s.pictures.shift() ?? null;
    else s.pictures.splice(picked.value - 1, 1);
  } else if (picked.value >= 0) {
    (marking.value === 'hide' ? s.hide.areas : marking.value === 'shape' ? s.shapes : s.labels).splice(picked.value, 1);
  }
  const groups = new Map<number, studio.Shape | studio.Label | studio.Logo | null>();
  for (const { item } of rows.value) {
    const group = item.layer?.group;
    if (group) groups.set(group, groups.has(group) ? null : item);
  }
  for (const item of groups.values()) if (item?.layer) item.layer.group = 0;
  picked.value = -1;
}

// Format
const formats: [ImageFormat, string][] = [
  ['jpeg', 'JPG'],
  ['png', 'PNG'],
  ['webp', 'WebP'],
  ['avif', 'AVIF'],
  ['tiff', 'TIFF'],
  ['bmp', 'BMP'],
  ['gif', 'GIF'],
  ['ico', 'ICO'],
];
const lossy = computed(() => studio.supportsLimit(s));
const opaque = computed(() => s.format === 'jpeg' || s.format === 'bmp');

async function keep() {
  if (!ready.value) return;
  commit();
  const savingState = history.value.current.snapshot;
  const result = await save();
  if (result && snapshot.value === savingState) {
    savedCopy = { settings: savingState, handle: result.handle };
    props.tab.session.dirty = false;
    keepSoon();
  }
}
const reviewBatch = ref(false);
function many() {
  if (conflict.value) panel.value = 'export';
  else if (s.hide.areas.length) reviewBatch.value = true;
  else openBatch();
}
function openBatch() {
  if (s.hide.areas.length || conflict.value) return;
  handoff.value = {
    steps: [
      ...studio.geometry(s),
      ...(s.sheet ? [{ op: 'straighten-page' } satisfies Operation] : []),
      ...studio.adjusted(s),
      ...studio.marks(s),
      ...studio.resizing(s),
      ...plainSteps().filter((o) => ['density', 'metadata', 'encode'].includes(o.op)),
    ],
    pattern: studio.pattern(s).replace('-edited', ''),
    files: [props.tab.file],
    extras: studio.extras(s),
  };
  if (s.sheet) notify('Pages will be found one by one', 'Each picture is straightened to its own sheet.');
  if (s.crop) notify('The crop stays with this picture', 'Review the full pictures in the batch.');
  showBatch();
}
const mm = computed(() => dims.value.o.map((v) => ((v / ppi.value) * 25.4).toFixed(1)));
useShortcuts({
  save: () => void keep().catch(report),
  'save-as': () => void keep().catch(report),
  undo,
  redo,
  delete: removeMark,
  'zoom-in': () => stage.value?.zoomTo(zoom.value * 1.25),
  'zoom-out': () => stage.value?.zoomTo(zoom.value / 1.25),
  'zoom-fit': () => stage.value?.fit(),
});
</script>
<template>
  <div class="studio">
    <div class="strip" role="toolbar" aria-label="Image tools">
      <h1 class="studio-name" :title="tab.title"><AppIcon name="image" :size="19" /><span>Image Studio</span></h1>
      <div class="seg" role="tablist" aria-label="Tools">
        <button
          v-for="p in topTools"
          :key="p.id"
          type="button"
          role="tab"
          :title="p.label"
          :aria-label="p.label"
          :aria-selected="panel === p.id"
          @click="panel = p.id"
        >
          <AppIcon :name="p.icon" :size="18" /><span class="bar-word">{{
            p.id === 'export' ? 'Compress & export' : p.id === 'rotate' ? 'Rotate & flip' : p.label
          }}</span>
        </button>
      </div>
      <span class="grow" />
      <StudioProject
        v-if="!needsCopy"
        studio="image"
        :file="tab.file"
        :pack="() => packPicture(toRaw(s))"
        :restore="openEdits"
        @kept="markKept"
      />
      <label v-if="info.pageSizes.length > 1" class="row pages"
        >Page
        <select
          v-model="page"
          class="select"
          :disabled="hasMarks(s) || !!s.cutout?.strokes.length"
          :title="hasMarks(s) || s.cutout?.strokes.length ? 'Undo marks and brush strokes to change pages' : undefined"
        >
          <option v-for="(_, i) in info.pageSizes" :key="i" :value="i">{{ i + 1 }} of {{ info.pageSizes.length }}</option>
        </select></label
      >
      <button
        v-if="!comparing"
        type="button"
        class="icon-btn"
        :aria-pressed="picking"
        title="Pick a colour from the picture"
        aria-label="Pick a colour from the picture"
        @click="picking = !picking"
      >
        <AppIcon name="brush" />
      </button>
      <button type="button" class="icon-btn" :disabled="!past.length" :title="hint('undo')" aria-label="Undo" @click="undo">
        <AppIcon name="undo" />
      </button>
      <button type="button" class="icon-btn" :disabled="!future.length" :title="hint('redo')" aria-label="Redo" @click="redo">
        <AppIcon name="redo" />
      </button>
      <div class="history-wrap" @focusout="leaveHistory">
        <button
          ref="historyButton"
          type="button"
          class="icon-btn history-btn"
          :aria-expanded="historyOpen"
          :aria-controls="historyOpen ? historyListId : undefined"
          :aria-label="historyButtonLabel"
          :title="historyButtonLabel"
          @click="toggleHistory"
        >
          <AppIcon name="history" />
          <span v-if="historySteps.length > 1" class="history-count num" aria-hidden="true">{{ historySteps.length - 1 }}</span>
        </button>
        <div
          v-if="historyOpen"
          ref="historyMenu"
          class="menu history-menu"
          role="region"
          aria-label="Edit history"
          @keydown="moveHistoryFocus"
          @keydown.esc.stop="closeHistory(true)"
        >
          <div class="history-head">
            <h3>History</h3>
            <span class="muted num">{{ historyIndex + 1 }} / {{ historySteps.length }}</span>
          </div>
          <ol :id="historyListId" class="history-list scroll" aria-label="Edit history steps">
            <li v-for="step in historySteps" :key="step.index">
              <button
                type="button"
                class="history-step"
                :class="step.state"
                :tabindex="step.state === 'current' ? 0 : -1"
                :aria-current="step.state === 'current' ? 'step' : undefined"
                :aria-label="stepAriaLabel(step)"
                @click="jumpTo(step.index)"
              >
                <span class="step-dot" aria-hidden="true" />
                <span class="clip grow">{{ step.label }}</span>
                <span v-if="step.state === 'current'" class="step-tag" aria-hidden="true">Now</span>
                <span v-else-if="step.state === 'future'" class="step-tag muted" aria-hidden="true">Undone</span>
              </button>
            </li>
          </ol>
          <p v-if="historySteps.length === 1" class="hint history-empty">Changes appear here as you edit.</p>
        </div>
      </div>
      <button type="button" class="btn quiet" aria-label="Reset" title="Reset" :disabled="!changed" @click="reset">
        <AppIcon name="retry" :size="18" /><span class="bar-word">Reset</span>
      </button>
    </div>
    <nav class="tool-rail scroll" aria-label="Image workspace">
      <div role="tablist" aria-label="Editing tools" aria-orientation="vertical">
        <button
          type="button"
          v-for="p in rail"
          :key="p.id"
          role="tab"
          :title="p.label"
          :aria-label="p.label"
          :aria-selected="panel === p.id"
          @click="
            panel = p.id;
            comparing = false;
          "
        >
          <AppIcon :name="p.icon" :size="17" /><span>{{ p.label }}</span>
        </button>
      </div>
      <div role="radiogroup" aria-label="Markup type">
        <button
          type="button"
          v-for="tool in tools"
          :key="tool.value"
          role="radio"
          :title="tool.label"
          :aria-label="tool.label"
          :aria-checked="panel === 'mark' && marking === tool.value"
          @click="markTool(tool.value)"
        >
          <AppIcon :name="tool.icon" :size="17" /><span>{{ tool.label }}</span>
        </button>
      </div>
      <div>
        <button
          type="button"
          :aria-pressed="guides"
          title="Safe margins and centre guides"
          aria-label="Safe margins and centre guides"
          @click="guides = !guides"
        >
          <AppIcon name="ruler" :size="17" /><span>Guides</span>
        </button>
        <button
          type="button"
          :aria-pressed="snap"
          title="Snap layers to centre"
          aria-label="Snap layers to centre"
          @click="snap = !snap"
        >
          <AppIcon name="edge-centre" :size="17" /><span>Snap</span>
        </button>
      </div>
    </nav>
    <StudioCompare
      v-if="comparing"
      :file="tab.file"
      :steps="steps"
      :extras="studio.extras(s)"
      :output="working ? null : output"
      :failed="!working && !!error"
    />
    <ZoomStage
      v-show="!comparing"
      ref="stage"
      v-model:zoom="zoom"
      :width="shown[0]"
      :height="shown[1]"
      :pan="panel !== 'mark' && panel !== 'crop' && panel !== 'page' && !picking && !(panel === 'cutout' && !!s.cutout)"
    >
      <template #default>
        <div class="sheet" :class="{ clipped: panel === 'crop' }">
          <canvas ref="canvas" class="checks" :class="{ exact: zoom >= 4 }" role="img" :aria-label="`${tab.title}, preview`" />
          <div v-if="split" class="before" :style="{ clipPath: 'inset(0 ' + (100 - divider) + '% 0 0)' }">
            <canvas ref="before" class="checks" role="img" aria-label="Before adjustments" />
          </div>
          <div v-if="split" class="divider" :style="{ left: divider + '%' }" />
          <div v-if="guides" class="guides" aria-hidden="true" />
          <AreaBox
            v-if="panel === 'crop' && !waitingForFrame"
            :area="box"
            :zoom="zoom"
            :max-w="shown[0]"
            :max-h="shown[1]"
            :ratio="held"
            label="Crop area"
            shade
            @change="setCrop"
            @done="commit"
          />
          <CornerBox v-if="aiming && s.sheet && !waitingForFrame" :corners="s.sheet" @change="corner" @done="commit" />
          <div v-if="zoom >= 8" class="pixels" aria-hidden="true" :style="{ backgroundSize: `${zoom}px ${zoom}px` }" />
          <div v-if="head !== 'none' && (panel === 'crop' || panel === 'resize')" class="head" aria-hidden="true">
            <i
              v-for="(n, i) in [0, 2]"
              :key="n"
              :style="{
                left: `${headBox.x}%`,
                width: `${headBox.w}%`,
                top: `${headBox.y + heads[head]![n]! * headBox.h}%`,
                height: `${(heads[head]![n + 1]! - heads[head]![n]!) * headBox.h}%`,
              }"
              >{{ i ? 'Chin' : 'Top of the head' }}</i
            >
          </div>
          <div v-if="panel === 'cutout' && s.cutout && !waitingForFrame" class="marks cross" @pointerdown="stroke">
            <svg v-if="trace.length" class="trace round" aria-hidden="true">
              <path
                :d="tracePath + (trace.length === 1 ? 'h0.1' : '')"
                :stroke="brush.keep ? '#1a8f4b' : '#d92d20'"
                stroke-opacity="0.5"
                :stroke-width="brush.width * Math.min(...shown) * zoom"
              />
            </svg>
          </div>
          <div v-if="picking" class="marks cross top" @pointermove="look" @pointerdown.stop="look" @click="take" />
          <div
            v-if="panel === 'mark' && !waitingForFrame"
            class="marks"
            :class="{ cross: marking !== 'text' }"
            @pointerdown="mark"
          >
            <template v-if="marking === 'hide'"
              ><AreaBox
                v-for="(a, i) in s.hide.areas"
                :key="i"
                :area="a"
                :zoom="zoom"
                :max-w="shown[0]"
                :max-h="shown[1]"
                :fixed="picked !== i"
                :label="`Hidden area ${i + 1}`"
                @pick="picked = i"
                @change="s.hide.areas[i] = studio.clamp($event, shown[0], shown[1])"
                @done="commit" />
              <div
                v-if="ghost"
                class="ghost"
                :style="{
                  left: `${ghost.x * zoom}px`,
                  top: `${ghost.y * zoom}px`,
                  width: `${ghost.w * zoom}px`,
                  height: `${ghost.h * zoom}px`,
                }"
            /></template>
            <template v-else-if="marking === 'shape'"
              ><AreaBox
                v-for="(p, i) in s.shapes"
                v-show="!p.layer?.hidden && !p.layer?.locked"
                :key="i"
                fixed
                :class="{ soft: picked !== i, faint: picked !== i }"
                :area="shapeBox(p)"
                :zoom="zoom"
                :max-w="shown[0]"
                :max-h="shown[1]"
                :label="`Shape ${i + 1}`"
                @pick="picked = i"
                @change="moveShape(p, $event)"
                @done="commit" /><svg v-if="trace.length > 1" class="trace" aria-hidden="true">
                <rect
                  v-if="pencil.kind === 'rectangle'"
                  :x="Math.min(trace[0]!.x, trace[1]!.x) * shown[0] * zoom"
                  :y="Math.min(trace[0]!.y, trace[1]!.y) * shown[1] * zoom"
                  :width="Math.abs(trace[0]!.x - trace[1]!.x) * shown[0] * zoom"
                  :height="Math.abs(trace[0]!.y - trace[1]!.y) * shown[1] * zoom"
                  :stroke="pencil.colour"
                />
                <ellipse
                  v-else-if="pencil.kind === 'ellipse'"
                  :cx="((trace[0]!.x + trace[1]!.x) / 2) * shown[0] * zoom"
                  :cy="((trace[0]!.y + trace[1]!.y) / 2) * shown[1] * zoom"
                  :rx="(Math.abs(trace[0]!.x - trace[1]!.x) / 2) * shown[0] * zoom"
                  :ry="(Math.abs(trace[0]!.y - trace[1]!.y) / 2) * shown[1] * zoom"
                  :stroke="pencil.colour"
                />
                <path v-else :d="tracePath" :stroke="pencil.colour" /></svg
            ></template>
            <AreaBox
              v-else-if="marking === 'picture' && picture && !picture.tile && !picture.layer?.hidden && !picture.layer?.locked"
              :area="logoBox"
              :zoom="zoom"
              :max-w="shown[0]"
              :max-h="shown[1]"
              fixed
              label="Picture"
              @change="moveLogo"
              @done="commit"
            />
            <template v-else-if="marking === 'text'"
              ><template v-for="(l, i) in s.labels" :key="i"
                ><AreaBox
                  v-if="!l.tile && !l.layer?.hidden && !l.layer?.locked"
                  fixed
                  :class="{ soft: picked !== i }"
                  :area="labelBox(l)"
                  :zoom="zoom"
                  :max-w="shown[0]"
                  :max-h="shown[1]"
                  :label="`Text ${i + 1}`"
                  @pick="picked = i"
                  @change="moveLabel(l, $event)"
                  @done="commit" /></template
            ></template>
          </div>
        </div>
      </template>
      <template #over
        ><div v-if="previewFault" class="fault note bad" role="alert">{{ previewFault }}</div>
        <div v-else-if="picking" class="fault note num" role="status">
          <i class="swatch" :style="{ background: seen?.hex }" />{{
            seen ? `${seen.hex} at ${seen.x}, ${seen.y}` : 'Point at a colour and select it'
          }}
        </div></template
      >
    </ZoomStage>
    <aside class="panel">
      <div ref="inspector" class="settings scroll stack">
        <p v-if="s.hide.areas.length && ['crop', 'cutout', 'page'].includes(panel)" role="status" class="warned">
          This view shows the source without privacy covers. Check the finished copy before sharing.
        </p>
        <p v-if="info.format === 'psd'" class="hint">This is the composite preview. Individual PSD layers aren’t editable.</p>
        <template v-if="panel === 'resize'">
          <h2>Resize</h2>
          <div class="wh">
            <label class="field"><span class="label">Width</span><NumberInput v-model="width" :unit="unit" :min="1" /></label>
            <button
              type="button"
              class="icon-btn lock"
              :aria-pressed="s.locked"
              :aria-label="
                s.locked
                  ? 'Proportions are kept. Select to set width and height separately'
                  : 'Width and height are separate. Select to keep proportions'
              "
              :title="s.locked ? 'Proportions kept' : 'Proportions free'"
              @click="lock"
            >
              <AppIcon :name="s.locked ? 'link' : 'link-off'" :size="18" />
            </button>
            <label class="field"><span class="label">Height</span><NumberInput v-model="height" :unit="unit" :min="1" /></label>
          </div>
          <SegmentedControl
            v-model="unit"
            label="Units"
            :options="[
              { value: 'px', label: 'px' },
              { value: '%', label: '%' },
              { value: 'mm', label: 'mm' },
              { value: 'cm', label: 'cm' },
              { value: 'in', label: 'in' },
            ]"
          />
          <label class="field"
            ><span class="label">Ready-made sizes</span
            ><select class="select" value="" @change="preset">
              <option value="">Choose a size</option>
              <option v-for="(p, i) in presets" :key="p.name" :value="i">{{ p.name }}</option>
            </select></label
          >
          <div class="field">
            <span class="label">Your sizes</span>
            <div v-for="x in settings.sizes" :key="x.name" class="row saved">
              <button type="button" class="btn grow" @click="useSize(x)">
                <span class="clip">{{ x.name }}</span><span class="muted num asks">{{ asks(x) }}</span></button
              ><button type="button" class="icon-btn" :aria-label="`Forget ${x.name}`" title="Forget" @click="forgetSize(x.name)">
                <AppIcon name="trash" :size="16" />
              </button>
            </div>
            <form v-if="naming !== null" class="row" @submit.prevent="keepSize().catch(report)">
              <input
                v-model="naming"
                class="input grow"
                aria-label="Name for this size"
                placeholder="Name"
                maxlength="80"
              /><button class="btn" :disabled="!naming.trim() || (everything && conflict)">Save</button>
            </form>
            <ToggleSwitch
              v-if="naming !== null"
              v-model="everything"
              label="With format, size limit and photo details"
              :hint="
                [formats.find(([f]) => f === s.format)?.[1], s.lossless && 'Lossless', s.limit && `up to ${bytes(s.limit)}`]
                  .filter(Boolean)
                  .join(', ')
              "
            />
            <button v-else type="button" class="link start" @click="naming = ''">
              Save {{ dims.o[0] }} × {{ dims.o[1] }} for later
            </button>
          </div>
          <div v-if="!s.locked && mismatch" class="field">
            <span class="label">When the shape is different</span>
            <div class="fits" role="radiogroup" aria-label="Fit">
              <button
                v-for="f in fits"
                :key="f.value"
                type="button"
                role="radio"
                :aria-checked="s.mode === f.value"
                @click="s.mode = f.value"
              >
                <i :class="f.value"><b /></i
                ><span
                  ><strong>{{ f.label }}</strong
                  ><span class="muted">{{ f.text }}</span></span
                >
              </button>
            </div>
          </div>
          <div v-if="!s.locked && mismatch && (s.mode === 'cover' || s.mode === 'pad')" class="field">
            <span class="label">{{ s.mode === 'cover' ? 'Part to keep' : 'Position' }}</span><AnchorPicker
              v-model="s.anchor"
              label="Position"
            />
          </div>
          <div v-if="s.mode === 'pad' && mismatch" class="field">
            <span class="label">Border colour</span><ColourField v-model="s.background" label="Border colour" />
          </div>
          <label class="field"
            ><span class="label">Guides for a face</span
            ><select v-model="head" class="select">
              <option value="none">Off</option>
              <option value="passport">Passport, 35 × 45 mm</option>
              <option value="square">Square, 2 × 2 in</option></select
            ><span v-if="head !== 'none'" class="hint">Only a help. Check the rules of the office you send it to.</span></label
          >
          <label class="field"
            ><span class="label">Print resolution</span
            ><NumberInput v-model="s.ppi" unit="PPI" :min="1" :max="10000" :placeholder="String(info.ppi ?? 'Not set')" /><span
              class="hint num"
              >Prints at {{ mm[0] }} × {{ mm[1] }} mm</span
            ></label
          >
          <div v-if="larger" class="note">
            <AppIcon name="info" :size="18" /><span
              >This is larger than the original, so it will look softer.
              <button
                type="button"
                class="link"
                @click="
                  s.upscale = false;
                  s.locked = true;
                  s.mode = 'fit';
                "
              >
                Don’t enlarge
              </button></span
            >
          </div>
          <ToggleSwitch v-if="!s.upscale" :model-value="true" label="Never enlarge" @update:model-value="s.upscale = true" />
          <button
            v-if="s.size"
            type="button"
            class="link start"
            @click="
              s.size = null;
              s.locked = true;
              s.mode = 'fit';
            "
          >
            Back to original size
          </button>
        </template>
        <template v-else-if="panel === 'crop'">
          <h2>Crop</h2>
          <div class="field">
            <span class="label">Shape</span>
            <div class="chips" role="radiogroup" aria-label="Shape">
              <button
                v-for="r in ratios"
                :key="r[0]"
                type="button"
                role="radio"
                :aria-checked="ratio === r[0]"
                @click="ratio = r[0]"
              >
                {{ r[1] }}
              </button>
            </div>
          </div>
          <div class="two">
            <label class="field"
              ><span class="label">Width</span
              ><NumberInput :model-value="box.w" unit="px" :min="1" @update:model-value="side('w', $event)" /></label
            ><label class="field"
              ><span class="label">Height</span
              ><NumberInput :model-value="box.h" unit="px" :min="1" @update:model-value="side('h', $event)"
            /></label>
          </div>
          <p v-if="cropBlocked" class="warned" role="status">
            Keep every cover and layer anchor inside the crop. Move a layer first to crop closer.
          </p>
          <p class="muted">Drag the frame or its handles. Arrow keys move it one pixel at a time, or ten with Shift.</p>
          <button
            v-if="s.crop"
            type="button"
            class="link start"
            @click="
              ratio = 'free';
              setCrop({ x: 0, y: 0, w: dims.g[0], h: dims.g[1] });
            "
          >
            Use the whole picture
          </button>
        </template>
        <template v-else-if="panel === 'cutout'">
          <h2>Background</h2>
          <template v-if="!s.cutout"
            ><p class="muted">Finds the main subject and clears the rest. The picture stays on this computer.</p>
            <button type="button" class="btn primary" @click="s.cutout = studio.separate()">
              <AppIcon name="cutout" :size="18" />Remove the background
            </button>
            <p class="muted">For a subject in front of an evenly lit green or blue wall, its colour is enough.</p>
            <button type="button" class="btn" @click="s.cutout = studio.separate(true)">
              <AppIcon name="brush" :size="18" />Remove a green or blue wall
            </button></template
          >
          <template v-else>
            <div class="field">
              <span class="label">New background</span>
              <div class="chips" role="radiogroup" aria-label="New background">
                <button
                  v-for="[f, n] in fills"
                  :key="f"
                  type="button"
                  role="radio"
                  :aria-checked="s.cutout.fill === f"
                  @click="f === 'picture' && !s.cutout.picture ? void chooseBackdrop() : (s.cutout.fill = f)"
                >
                  {{ n }}
                </button>
              </div>
            </div>
            <ColourField
              v-if="s.cutout.fill === 'colour' || s.cutout.fill === 'gradient'"
              v-model="s.cutout.colour"
              :label="s.cutout.fill === 'gradient' ? 'First colour' : 'Background colour'"
            />
            <template v-if="s.cutout.fill === 'gradient'"
              ><ColourField v-model="s.cutout.second" label="Second colour" /><SliderField
                v-model="s.cutout.angle"
                label="Direction"
                :min="0"
                :max="360"
                unit="°"
                :rest="90"
            /></template>
            <SliderField v-if="s.cutout.fill === 'blur'" v-model="s.cutout.blur" label="Blur" :min="1" :rest="40" />
            <template v-if="s.cutout.fill === 'picture'"
              ><button type="button" class="btn" @click="chooseBackdrop">
                <AppIcon name="image" :size="16" /><span class="clip">{{ s.cutout.picture?.name }}</span></button
              ><span class="hint">It fills the area behind the subject. Other panels show it.</span></template
            >
            <template v-if="s.cutout.wall">
              <hr class="rule" />
              <div class="field">
                <span class="label">Colour of the wall</span>
                <ColourField v-if="s.cutout.wall.colour" v-model="s.cutout.wall.colour" label="Colour of the wall" />
                <span v-else class="hint">Taken from the rim of the picture.</span>
                <button type="button" class="link start" @click="pickWall">Pick it from the picture</button>
                <button v-if="s.cutout.wall.colour" type="button" class="link start" @click="s.cutout.wall.colour = null">
                  Take it from the rim
                </button>
              </div>
              <SliderField v-model="s.cutout.wall.reach" label="Shadows and folds of the wall" :rest="35" /><SliderField
                v-model="s.cutout.wall.spill"
                label="Take its light off the subject"
                :rest="100"
                unit="%"
              />
            </template>
            <hr class="rule" />
            <SegmentedControl
              :model-value="brush.keep ? 'keep' : 'remove'"
              label="Brush"
              :options="[
                { value: 'remove', label: 'Take away' },
                { value: 'keep', label: 'Bring back' },
              ]"
              @update:model-value="brush.keep = $event === 'keep'"
            />
            <p class="muted">Paint over parts that were cut wrongly.</p>
            <SliderField
              :model-value="Math.round(brush.width * 1000) / 10"
              label="Brush size"
              :min="0.5"
              :max="30"
              :step="0.5"
              unit="%"
              @update:model-value="brush.width = $event / 100"
            />
            <button v-if="s.cutout.strokes.length" type="button" class="link start" @click="s.cutout.strokes = []">
              Remove all brush strokes
            </button>
            <hr class="rule" />
            <SliderField v-model="s.cutout.edge.soft" label="Soft edge" :rest="50" /><SliderField
              v-model="s.cutout.edge.grow"
              label="Smaller or larger"
              :min="-100"
              :rest="0"
            /><ToggleSwitch
              v-if="!s.cutout.wall"
              v-model="s.cutout.edge.fine"
              label="Follow fine edges"
              hint="Hair and other small detail"
            /><ToggleSwitch
              v-if="!s.cutout.wall"
              v-model="s.cutout.edge.clean"
              label="Clean soft edges"
              hint="Takes the old background out of hair"
            />
            <button type="button" class="link start" @click="s.cutout = null">Bring back the original background</button>
          </template>
        </template>
        <template v-else-if="panel === 'page'">
          <h2>Scan clean-up</h2>
          <p class="muted">For a photo of a page, receipt or whiteboard: flatten it and remove the shadows.</p>
          <p v-if="hasMarks(s)" class="warned">
            Change the page or its corners before adding marks. Straightening could displace a layer or reveal hidden details.
          </p>
          <template v-else-if="!s.sheet"
            ><button type="button" class="btn" :disabled="finding" @click="findPage">
              <AppIcon name="crop" :size="18" />{{ finding ? 'Looking for the page…' : 'Straighten the page' }}
            </button></template
          >
          <template v-else>
            <div v-if="unsure && placing" class="note">
              <AppIcon name="info" :size="18" />No clear page edge was found. Drag the four corners onto the page.
            </div>
            <p v-else-if="placing" class="muted">Drag the corners if they’re not exactly on the page. Arrow keys work too.</p>
            <button type="button" class="btn" :class="{ primary: placing }" @click="placing = !placing">
              {{ placing ? 'Show the result' : 'Adjust the corners' }}
            </button>
            <button type="button" class="link start" @click="placed(() => {})">Don’t straighten</button>
          </template>
          <div class="field">
            <span class="label">White paper</span><SegmentedControl v-model="s.look" label="White paper" :options="looks" />
            <span class="hint">Evens out light and shadow. Best for text, not for photos.</span>
          </div>
        </template>
        <template v-else-if="panel === 'rotate'">
          <h2>Rotate and flip</h2>
          <div class="four">
            <button type="button" class="btn" @click="quarter(false)"><AppIcon name="rotate-left" />Left</button
            ><button type="button" class="btn" @click="quarter(true)"><AppIcon name="rotate" />Right</button
            ><button type="button" class="btn" :class="{ on: s.flipH }" :aria-pressed="s.flipH" @click="mirror('h')">
              <AppIcon name="flip-h" />Mirror</button
            ><button type="button" class="btn" :class="{ on: s.flipV }" :aria-pressed="s.flipV" @click="mirror('v')">
              <AppIcon name="flip-v" />Flip
            </button>
          </div>
          <p v-if="hasMarks(s)" class="hint">
            Rotate and flip move the layers and covers. Text stays readable when mirrored. Straighten before placing marks.
          </p>
          <SliderField v-else v-model="straighten" label="Straighten" :min="-15" :max="15" :step="0.1" unit="°" :rest="0" />
          <p v-if="!hasMarks(s)" class="muted">
            Straightening trims the empty corners. Double-click the slider to return to zero.
          </p>
        </template>
        <template v-else-if="panel === 'adjust'">
          <div class="row">
            <h2 class="grow">Light and colour</h2>
            <button type="button" class="link" @click="s.adjust = { ...studio.neutral }">Reset</button>
          </div>
          <svg
            class="histogram"
            viewBox="0 0 256 48"
            preserveAspectRatio="none"
            role="img"
            aria-label="Preview brightness distribution, dark to light"
          >
            <rect v-for="(n, i) in bins" :key="i" :x="i * 4" :y="48 - histHeight(n)" width="3.5" :height="histHeight(n)" />
          </svg>
          <div class="row">
            <button type="button" class="btn grow" :disabled="waitingForFrame || !bins.some(Boolean)" @click="enhance(75)">
              <AppIcon name="star" :size="15" />Auto enhance
            </button>
            <button type="button" class="btn" :aria-pressed="split" @click="split = !split">Before / after</button>
          </div>
          <SliderField
            v-if="enhanced"
            :model-value="strength"
            label="Enhance amount"
            unit="%"
            :rest="0"
            @update:model-value="enhance"
          />
          <SliderField v-if="split" v-model="divider" label="Before adjustments" unit="%" :rest="50" />
          <SliderField v-model="s.adjust.exposure" label="Exposure" :min="-3" :max="3" :step="0.05" :rest="0" /><SliderField
            v-model="s.adjust.brightness"
            label="Brightness"
            :min="-100"
            :rest="0"
          /><SliderField v-model="s.adjust.contrast" label="Contrast" :min="-100" :rest="0" /><SliderField
            v-model="s.adjust.gamma"
            label="Midtones"
            :min="0.3"
            :max="3"
            :step="0.01"
            :rest="1"
          />
          <div class="field">
            <span class="label">Tone curve</span
            ><SegmentedControl
              v-model="tone"
              label="Curve"
              :options="Object.entries(tones).map(([value, [label]]) => ({ value: value as keyof typeof tones, label }))"
            /><CurveEditor :key="tone" v-model="s.adjust[tone]" :label="`${tones[tone][0]} tones`" :colour="tones[tone][1]" />
          </div>
          <hr class="rule" />
          <SliderField v-model="s.adjust.temperature" label="Warmth" :min="-100" :rest="0" /><SliderField
            v-model="s.adjust.tint"
            label="Tint"
            :min="-100"
            :rest="0"
          /><SliderField v-model="s.adjust.saturation" label="Saturation" :min="-100" :rest="0" /><SliderField
            v-model="s.adjust.vibrance"
            label="Vibrance"
            :min="-100"
            :rest="0"
          /><ToggleSwitch v-model="s.adjust.grayscale" label="Black and white" />
          <hr class="rule" />
          <SliderField v-model="s.adjust.sharpen" label="Sharpen" :rest="0" /><SliderField
            v-model="s.adjust.denoise"
            label="Reduce noise"
            :rest="0"
          /><SliderField v-model="s.adjust.blur" label="Blur" :rest="0" />
        </template>
        <template v-else-if="panel === 'mark'">
          <h2>{{ tools.find((t) => t.value === marking)?.label }}</h2>
          <div v-if="selected?.item.layer?.group" class="row">
            <span class="hint grow"
              >Group {{ selected.item.layer.group }} moves together. Unlock and show all members to move.</span
            >
            <button type="button" class="link" @click="organise([selected], 'ungroup')">Ungroup</button>
          </div>
          <div v-if="locked && selected" class="row">
            <span class="muted grow">This layer is locked.</span>
            <button type="button" class="btn" @click="layerEdit(selected, 'locked')">Unlock</button>
          </div>
          <div v-else-if="position" class="row">
            <label class="field grow"
              ><span class="label">Centre X</span
              ><NumberInput
                :model-value="position.x * dims.c[0]"
                :min="0"
                :max="dims.c[0]"
                unit="px"
                @update:model-value="locate('x', $event)"
            /></label>
            <label class="field grow"
              ><span class="label">Centre Y</span
              ><NumberInput
                :model-value="position.y * dims.c[1]"
                :min="0"
                :max="dims.c[1]"
                unit="px"
                @update:model-value="locate('y', $event)"
            /></label>
            <button
              type="button"
              class="icon-btn"
              title="Centre layer"
              aria-label="Centre layer"
              @click="translate(rows, position, 0.5 - position.x, 0.5 - position.y)"
            >
              <AppIcon name="edge-centre" />
            </button>
          </div>
          <template v-if="locked"><p class="hint">Select another layer or choose a tool to start a new one.</p></template>
          <template v-else-if="marking === 'hide'">
            <p class="muted">Drag over anything you want to hide, such as a face, name or address.</p>
            <SegmentedControl
              v-model="s.hide.mode"
              label="Hide with"
              :options="[
                { value: 'opaque', label: 'Solid' },
                { value: 'pixelate', label: 'Pixels' },
                { value: 'blur', label: 'Blur' },
              ]"
            />
            <div v-if="s.hide.mode !== 'opaque'" class="note warn">
              <AppIcon name="warning" :size="18" />Blurred or pixelated text can sometimes be recovered. Use Solid for private
              information.
            </div>
            <button type="button" class="btn" @click="addArea"><AppIcon name="plus" :size="16" />Add an area</button>
            <button v-if="picked >= 0" type="button" class="btn" @click="removeMark">
              <AppIcon name="trash" :size="16" />Remove selected area
            </button>
          </template>
          <template v-else-if="marking === 'shape'">
            <p class="muted">Choose a shape and drag on the picture.</p>
            <div class="chips" role="radiogroup" aria-label="Shape to draw">
              <button
                v-for="k in shapeKinds"
                :key="k.value"
                type="button"
                role="radio"
                :aria-checked="pencil.kind === k.value"
                @click="
                  pencil.kind = k.value;
                  picked = -1;
                "
              >
                <AppIcon :name="k.icon" :size="16" />{{ k.label }}
              </button>
            </div>
            <div class="field">
              <span class="label">Colour</span
              ><ColourField :model-value="ink.colour" label="Shape colour" @update:model-value="restyle({ colour: $event })" />
            </div>
            <SliderField
              :model-value="Math.round(ink.width * 1000) / 10"
              label="Thickness"
              :min="0.1"
              :max="6"
              :step="0.1"
              unit="%"
              @update:model-value="restyle({ width: $event / 100 })"
            /><SliderField
              :model-value="Math.round(ink.opacity * 100)"
              label="Strength"
              :min="5"
              unit="%"
              @update:model-value="restyle({ opacity: $event / 100 })"
            /><ToggleSwitch v-if="canFill" v-model="filled" label="Filled" />
            <button v-if="pencil.kind !== 'polyline'" type="button" class="btn" @click="placeShape">
              <AppIcon name="plus" :size="16" />Place in the middle
            </button>
            <button v-if="shape" type="button" class="btn" @click="removeMark">
              <AppIcon name="trash" :size="16" />Remove selected shape
            </button>
          </template>
          <template v-else-if="marking === 'picture'">
            <p class="muted">Add a logo or another picture. PNG keeps its transparent parts.</p>
            <button type="button" class="btn" @click="chooseLogo()">
              <AppIcon name="image" :size="16" /><span class="clip">{{ picture?.file.name ?? 'Choose a picture' }}</span>
            </button>
            <button type="button" v-if="picture && s.pictures.length < 6" class="link start" @click="chooseLogo(true)">
              Add another picture
            </button>
            <template v-if="picture"
              ><SliderField
                :model-value="Math.round(picture.width * 100)"
                label="Size"
                :min="1"
                unit="%"
                @update:model-value="picture.width = $event / 100"
              /><SliderField
                :model-value="Math.round(picture.opacity * 100)"
                label="Strength"
                :min="5"
                unit="%"
                @update:model-value="picture.opacity = $event / 100"
              /><SliderField v-model="picture.angle" label="Angle" :min="-180" :max="180" unit="°" :rest="0" /><ToggleSwitch
                v-if="!picture.layer?.group"
                v-model="picture.tile"
                label="Repeat across the picture"
              />
              <button type="button" class="btn" @click="removeMark">
                <AppIcon name="trash" :size="16" />Remove picture
              </button></template
            >
          </template>
          <template v-else>
            <div class="two">
              <button type="button" class="btn" @click="addText()">Add text</button
              ><button type="button" class="btn" @click="addText(true)">Add watermark</button>
            </div>
            <template v-if="label"
              ><label class="field"><span class="label">Text</span><textarea v-model="label.text" class="input" rows="2" /></label
              ><SliderField
                :model-value="Math.round(label.size * 1000) / 10"
                label="Size"
                :min="1"
                :max="60"
                :step="0.5"
                unit="%"
                @update:model-value="label.size = $event / 100"
              /><SliderField
                :model-value="Math.round(label.opacity * 100)"
                label="Strength"
                :min="5"
                unit="%"
                @update:model-value="label.opacity = $event / 100"
              /><SliderField v-model="label.angle" label="Angle" :min="-180" :max="180" unit="°" :rest="0" />
              <div class="field"><span class="label">Colour</span><ColourField v-model="label.colour" label="Text colour" /></div>
              <ToggleSwitch v-model="label.bold" label="Bold" /><ToggleSwitch
                v-if="!label.layer?.group"
                v-model="label.tile"
                label="Repeat across the picture"
              /><button type="button" class="btn" @click="removeMark">
                <AppIcon name="trash" :size="16" />Remove this text
              </button></template
            >
          </template>
        </template>
        <template v-else>
          <h2>Format and quality</h2>
          <div class="field">
            <span class="label">Save as</span>
            <div class="chips" role="radiogroup" aria-label="Format">
              <button
                v-for="[f, n] in formats"
                :key="f"
                type="button"
                role="radio"
                :aria-checked="s.format === f"
                @click="setFormat(f)"
              >
                {{ n }}
              </button>
            </div>
          </div>
          <ToggleSwitch
            v-if="s.format === 'webp'"
            :model-value="s.lossless"
            @update:model-value="setLossless"
            label="Lossless"
            hint="Identical pixels, larger file"
          />
          <p v-if="s.format === 'avif'" class="hint">
            {{
              dims.o[0] * dims.o[1] >= 4_000_000
                ? 'Large AVIF photos can take a few seconds to encode.'
                : 'AVIF encoding takes a moment longer than JPG or WebP.'
            }}
          </p>

          <SliderField v-if="lossy && !s.limit" v-model="s.quality" label="Quality" :min="1" :rest="90" unit="%" />
          <div v-if="lossy || s.limit" class="field">
            <span class="label">Size limit</span><SizeLimit :invalid="conflict" v-model="s.limit" label="Size limit" /><span
              class="hint"
              >Optional. Finds the best quality that fits.</span
            >
          </div>
          <div v-if="opaque && (info.alpha || s.cutout?.fill === 'clear')" class="field">
            <span class="label">Background for transparent areas</span><ColourField v-model="s.background" label="Background" />
            <p class="hint">{{ s.format === 'jpeg' ? 'JPG' : 'BMP' }} fills transparent areas. Choose PNG to keep them.</p>
          </div>
          <label class="field"
            ><span class="label">Photo details</span
            ><span v-if="s.hide.areas.length" class="hint">Photo details are removed when areas are hidden.</span
            ><select v-else v-model="s.policy" class="select">
              <option value="remove-personal">Remove personal details</option>
              <option value="preserve">Keep everything</option>
              <option value="strip">Remove everything</option></select
            ><span v-if="info.hasGps && !s.hide.areas.length" class="hint">{{
              s.policy === 'preserve'
                ? 'The location where this was taken will be included.'
                : 'The location stored in this picture will be removed.'
            }}</span></label
          >
        </template>
      </div>
      <ImageLayers
        v-if="panel === 'mark' || panel === 'adjust' || rows.length || s.hide.areas.length"
        :rows="rows"
        :active="selected"
        :name="tab.title"
        :covered="s.hide.areas.length"
        :expanded="openLayers"
        @toggle="openLayers = !openLayers"
        @covers="markTool('hide')"
        @select="markTool($event.kind, $event.index)"
        @edit="layerEdit"
        @layout="organise"
      />
      <footer class="stack">
        <div v-if="conflict" class="stack tight" role="alert">
          <span class="warned">This format can’t guarantee the {{ s.limit?.toLocaleString() }} byte limit.</span>
          <div class="row">
            <button
              type="button"
              class="btn"
              @click="
                setFormat('webp');
                setLossless(false);
              "
            >
              Use lossy WebP
            </button>
            <button type="button" class="link" @click="s.limit = null">Remove limit</button>
          </div>
        </div>
        <div v-else-if="tooLarge" class="bad" role="alert">
          This copy exceeds the requested size. Lower the dimensions or raise the limit.
        </div>
        <div v-else class="total" aria-live="polite">
          <div class="big num">{{ dims.o[0] }} × {{ dims.o[1] }}<span class="muted"> px</span></div>
          <div class="muted num">
            {{
              error && !working
                ? ''
                : output && !working
                  ? `${bytes(output.facts.bytes)}, ${change(tab.file.bytes, output.facts.bytes).toLowerCase()}`
                  : 'Calculating size…'
            }}
          </div>
        </div>
        <div v-if="error && !working && !conflict" class="bad" role="alert">
          {{ explain(error).title }}. {{ explain(error).next }}
        </div>
        <div v-for="w in working ? [] : (output?.facts.warnings ?? [])" :key="w.code" class="hint">{{ note(w) }}.</div>
        <div v-if="unkept" class="hint warned" role="status">{{ unkeptSays(unkept) }}</div>
        <button type="button" class="btn primary big wide" :disabled="!ready" :title="hint('save')" @click="keep">
          <AppIcon name="save" />{{ saving ? 'Saving…' : 'Save a copy' }}
        </button>
        <div class="row">
          <button
            type="button"
            class="btn grow"
            :aria-pressed="comparing"
            :disabled="conflict"
            title="Compare the finished file with the picture before saving"
            @click="comparing = !comparing"
          >
            <AppIcon :name="comparing ? 'pen' : 'compare'" :size="16" />{{ comparing ? 'Edit' : 'Compare' }}
          </button>
          <CopyResult v-if="output && !conflict" small :handle="output.handle" :disabled="!ready" />
        </div>
        <NextSteps v-if="output && !conflict" source="picture" :outputs="[output]" :disabled="!ready" />
        <button type="button" class="link centre" @click="many">Use these settings on many images</button>
      </footer>
    </aside>
    <div class="status num" role="status">
      <span>Original {{ info.width }} × {{ info.height }}, {{ info.format.toUpperCase() }}, {{ bytes(tab.file.bytes) }}</span
      ><span v-if="info.profile" class="clip">{{ info.profile }}</span
      ><span v-if="info.extensionMismatch" class="warned">The file’s extension doesn’t match its contents</span
      ><span class="grow" /><span
        >{{ s.format.toUpperCase() }} {{ s.ppi ? '· ' + s.ppi + ' PPI' : ''
        }}{{ s.limit ? ' · ≤ ' + s.limit.toLocaleString() + ' B' : '' }}</span
      >
      <span>{{ tab.session.dirty ? 'Unsaved changes' : 'No changes' }}</span>
    </div>
    <ModalDialog v-if="reviewBatch" title="Save this picture separately" @close="reviewBatch = false">
      <p>
        Covered areas belong to this picture. Batch cannot place them safely on other images. Review the finished copy before
        sharing it.
      </p>
      <div class="actions">
        <button type="button" class="btn" autofocus @click="reviewBatch = false">Cancel</button>
        <button
          type="button"
          class="btn primary"
          @click="
            reviewBatch = false;
            panel = 'export';
          "
        >
          Review export
        </button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.studio {
  height: 100%;
  display: grid;
  grid-template: 52px minmax(0, 1fr) 28px / 132px minmax(0, 1fr) 320px;
}
.strip {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 12px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
}
.strip .seg button {
  display: flex;
  align-items: center;
  gap: 7px;
}
.history-wrap {
  position: relative;
  display: flex;
  align-items: center;
}
.history-btn {
  position: relative;
}
.history-count {
  position: absolute;
  top: 2px;
  right: 2px;
  min-width: 15px;
  height: 15px;
  padding: 0 3px;
  border-radius: 99px;
  background: var(--action);
  color: var(--on-action);
  font-size: 10px;
  font-weight: 600;
  line-height: 15px;
  text-align: center;
  pointer-events: none;
}
.history-menu {
  position: absolute;
  top: calc(100% + 6px);
  right: 0;
  z-index: 30;
  width: 248px;
  max-width: calc(100vw - 24px);
  padding: 8px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  background: var(--raised);
  box-shadow: var(--shadow-2);
  display: grid;
  gap: 6px;
}
.history-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 2px 6px;
  font-size: 12.5px;
}
.history-list {
  padding: 3px;
  max-height: min(280px, calc(100vh - 140px));
  display: grid;
  gap: 2px;
}
.history-step {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 30px;
  padding: 4px 8px;
  border-radius: var(--r-s);
  border: 1px solid transparent;
  text-align: left;
  font-size: 13px;
  color: var(--ink);
  transition:
    background var(--fast),
    border-color var(--fast),
    color var(--fast);
}
.history-step:hover {
  background: var(--sunken);
}
.history-step.current {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
  font-weight: 550;
}
.history-step.future {
  color: var(--muted);
}
.step-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex: none;
  background: var(--line-strong);
}
.history-step.current .step-dot {
  background: var(--action);
}
.history-step.future .step-dot {
  background: transparent;
  border: 1.5px solid var(--line-strong);
}
.step-tag {
  font-size: 11.5px;
  font-weight: 500;
  flex: none;
}
.history-empty {
  padding: 0 6px 2px;
}
@media (forced-colors: active) {
  .history-menu {
    border: 1px solid CanvasText;
  }
  .history-step.current {
    background: Highlight;
    color: HighlightText;
    forced-color-adjust: none;
  }
}
.panel {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.settings {
  flex: 1;
  padding: 16px;
  gap: 12px;
}
footer {
  padding: 12px 16px;
  border-top: 1px solid var(--line);
  gap: 10px;
}
.big.num {
  font: 600 21px/1.2 var(--display);
  letter-spacing: -0.012em;
}
.big .muted {
  font-size: 15px;
  font-weight: 450;
}
.status {
  overflow: hidden;
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 0 14px;
  background: var(--panel);
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: 12.5px;
  white-space: nowrap;
}
.warned {
  color: var(--warn);
}
.sheet {
  position: absolute;
  inset: 0;
}
.clipped {
  overflow: clip;
  overflow-clip-margin: 12px;
}
.sheet canvas.exact {
  image-rendering: pixelated;
}
.sheet canvas {
  width: 100%;
  height: 100%;
}
.checks {
  background: repeating-conic-gradient(#e4e8e6 0 25%, #fff 0 50%) 0 0 / 18px 18px;
}
.pages {
  gap: 8px;
  color: var(--muted);
}
.pages .select {
  width: 104px;
}
.saved {
  gap: 4px;
}
.saved .btn {
  flex-direction: column;
  align-items: flex-start;
  gap: 0;
  height: auto;
  min-width: 0;
  padding-block: 5px;
  text-align: left;
}
.saved .btn .clip {
  max-width: 100%;
}
.asks {
  font-size: 12.5px;
  font-weight: 450;
  white-space: normal;
}
.pixels {
  position: absolute;
  inset: 0;
  pointer-events: none;
  background-image:
    linear-gradient(to right, rgb(128 128 128 / 0.5) 1px, transparent 1px),
    linear-gradient(to bottom, rgb(128 128 128 / 0.5) 1px, transparent 1px);
}
.head {
  position: absolute;
  inset: 0;
  pointer-events: none;
}
.head i {
  position: absolute;
  background: rgb(47 111 222 / 0.22);
  border-block: 1.5px solid #2f6fde;
  color: #fff;
  font: 600 12px/1.3 var(--body, sans-serif);
  text-shadow: 0 0 3px #000;
  padding: 1px 6px;
  overflow: hidden;
}
.round path {
  stroke-linecap: round;
  stroke-linejoin: round;
}
.top {
  z-index: 4;
}
.swatch {
  width: 20px;
  height: 20px;
  border-radius: 5px;
  border: 1px solid var(--line-strong);
}
.marks {
  position: absolute;
  inset: 0;
}
.cross {
  cursor: crosshair;
  touch-action: none;
}
.ghost {
  position: absolute;
  outline: 1.5px dashed var(--focus);
  background: var(--mark);
  pointer-events: none;
}
.trace {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
  fill: none;
  stroke-width: 2;
}
.faint:not(:hover, :focus-visible) {
  outline-color: transparent;
}
.soft {
  outline-style: dashed;
  outline-color: rgb(255 255 255 / 0.8);
}
.fault {
  position: absolute;
  top: 14px;
  left: 50%;
  translate: -50% 0;
  box-shadow: var(--shadow-2);
}
.wh {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 34px minmax(0, 1fr);
  gap: 4px;
  align-items: end;
}
.two,
.chips button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.four {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.btn.on {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}
.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.chips button {
  min-height: 32px;
  padding: 0 12px;
  border-radius: 9px;
  border: 1px solid var(--line);
  font-size: 13px;
  max-width: 100%;
}
.chips button:hover {
  border-color: var(--line-strong);
}
.chips [aria-checked='true'],
.chips [aria-pressed='true'] {
  background: var(--tint);
  border-color: var(--action);
  color: var(--tint-ink);
}
.fits {
  display: grid;
  gap: 4px;
}
.fits button {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 7px 8px;
  border-radius: var(--r);
  text-align: left;
  border: 1px solid transparent;
}
.fits button:hover {
  background: var(--sunken);
}
.fits [aria-checked='true'] {
  background: var(--tint);
  border-color: var(--action);
}
.fits button > span {
  display: grid;
  font-size: 13px;
  line-height: 1.35;
}
.fits i {
  position: relative;
  flex: none;
  width: 38px;
  height: 38px;
  border: 1.5px solid var(--line-strong);
  border-radius: 5px;
  background: var(--panel);
}
.fits b {
  position: absolute;
  background: var(--action);
  opacity: 0.8;
  border-radius: 2px;
}
.cover b {
  inset: 2px -7px;
  clip-path: inset(0 9px);
  box-shadow: none;
}
.pad b,
.fit b {
  inset: 9px 2px;
}
.stretch b {
  inset: 2px;
}
.fits i.fit {
  height: 24px;
  margin: 7px 0;
}
.fits i.fit b {
  inset: 2px;
}
.start {
  justify-self: start;
}
.centre {
  justify-self: center;
}
.studio-name {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 15px;
  margin: 0 12px 0 0;
  white-space: nowrap;
}
.studio-name svg {
  color: var(--action);
}
.tool-rail {
  padding: 10px 8px;
  background: var(--panel);
  border-right: 1px solid var(--line);
}
.tool-rail > div + div {
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
}
.tool-rail button {
  display: flex;
  gap: 10px;
  align-items: center;
  width: 100%;
  min-height: 36px;
  padding: 4px 10px;
  border-radius: 7px;
  font-size: 13px;
}
.tool-rail button:hover {
  background: var(--sunken);
}
.tool-rail button:is([aria-selected='true'], [aria-pressed='true'], [aria-checked='true']) {
  color: var(--action);
  background: var(--tint);
  font-weight: 600;
}
.histogram {
  width: 100%;
  height: 48px;
  background: var(--sunken);
  border-radius: 6px;
  fill: var(--action);
  flex: none;
}
.before,
.divider,
.guides {
  position: absolute;
  pointer-events: none;
  inset: 0;
}
.divider {
  width: 2px;
  box-shadow: 0 0 3px #000b;
  background: white;
}
.guides {
  inset: 5%;
  border: 1px dashed white;
  filter: drop-shadow(0 0 1px black);
  background:
    linear-gradient(to right, transparent calc(50% - 0.5px), white 50%, transparent calc(50% + 0.5px)),
    linear-gradient(transparent calc(50% - 0.5px), white 50%, transparent calc(50% + 0.5px));
}
.strip {
  container: imagebar / inline-size;
}
@container imagebar (max-width: 1080px) {
  .studio-name span,
  .strip .btn .bar-word {
    display: none;
  }
}
@container imagebar (max-width: 905px) {
  .strip .bar-word {
    display: none;
  }
}
@media (max-height: 720px) {
  .panel {
    overflow-y: auto;
  }
  .settings {
    min-height: 185px;
  }
  footer {
    gap: 6px;
    padding-block: 8px;
  }
}
@media (max-width: 1100px) {
  .tool-rail button span {
    display: none;
  }
  .tool-rail button {
    justify-content: center;
  }
  .studio {
    grid-template-columns: 56px minmax(0, 1fr) 298px;
  }
}
/* The tools go on in a second row, and the history opens from the edge of the window instead of its button. */
@media (max-width: 760px) {
  .studio {
    grid-template-rows: max-content minmax(0, 1fr) 28px;
  }
  .strip {
    position: relative;
    z-index: 13;
    flex-wrap: wrap;
    min-height: 48px;
    padding-block: 4px;
  }
  .history-wrap {
    position: static;
  }
  .history-menu {
    top: calc(100% + 4px);
    right: 8px;
  }
  .history-list {
    max-height: max(96px, 100vh - 210px);
  }
}
/* A very short window, such as at 200% zoom: the panel scrolls as one, or the choices are squeezed away. */
@media (max-height: 480px) {
  .panel {
    overflow-y: auto;
  }
  .settings {
    flex: none;
    overflow: visible;
  }
}
</style>
