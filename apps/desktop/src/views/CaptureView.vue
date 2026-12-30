<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import type { MenuEntry } from '@/components/work/action';
import NoticeLine from '@/components/work/NoticeLine.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import StatusBar from '@/components/work/StatusBar.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import InspectOptions from '@/capture/inspect/InspectOptions.vue';
import InspectStage from '@/capture/inspect/InspectStage.vue';
import CapturePlaces from '@/capture/library/CapturePlaces.vue';
import RecentTray from '@/capture/library/RecentTray.vue';
import { detailsOf, tagCounts } from '@/capture/library/meta';
import RecordOptions from '@/capture/record/RecordOptions.vue';
import RecordStage from '@/capture/record/RecordStage.vue';
import ShotOptions from '@/capture/shot/ShotOptions.vue';
import ShotStage, { type ShotSource } from '@/capture/shot/ShotStage.vue';
import { useCaptureSession } from '@/capture/session';
import { useTakes } from '@/capture/takes';
import { useTakeWords } from '@/capture/words';
import ChosenCapture from '@/capture/ui/ChosenCapture.vue';
import RecordingTime from '@/capture/ui/RecordingTime.vue';
import FramePanel from '@/capture/frame/FramePanel.vue';
import { DEFAULT_FRAME_CONFIG, cloneFrameConfig, toFrameOperation, type FrameConfig } from '@/capture/frame/frame';
import MarkView from '@/capture/marks/MarkView.vue';
import RedactPanel from '@/capture/redact/RedactPanel.vue';
import { DEFAULT_REDACT_MODE, type RedactBox, type RedactMode } from '@/capture/redact/redact';
import { mediaUrl } from '@/lib/clip';
import {
  native,
  nativeCaptureCapabilities,
  nativeCaptureMonitors,
  nativeOverlayOpen,
  nativePinOpen,
  type NativeCaptureCapabilities,
  type NativeMonitor,
} from '@/lib/bridge';
import {
  application,
  describeCapabilities,
  estimatedMbPerMinute,
  registerCaptureOwner,
  support,
  webview,
  type CaptureCleanupItem,
  type Host,
  type Sink,
} from '@/lib/capture';
import { bytes, plural } from '@/lib/format';
import { combo, label } from '@/lib/shortcuts';
import { activeId, notify, report, saveSettings, settings, unsaved } from '@/lib/store';
import type { IconName } from '@/lib/icons';

type Mode = 'screenshot' | 'record' | 'inspect';
type Tool = 'area' | 'window' | 'screen' | 'scrolling' | 'text' | 'colour' | 'record';

const props = defineProps<{
  id: string;
  files?: OpenedFile[];
  values?: Record<string, string>;
  host?: Host;
  sink?: Sink;
}>();

const host = props.host ?? webview();
const sink = props.sink ?? application;
const can = support(host);

const initialMode = (): Mode => {
  if (props.files?.length) return 'inspect';
  const v = props.values?.mode;
  if (v === 'record' || v === 'inspect' || v === 'screenshot') return v;
  return 'screenshot';
};
const mode = ref<Mode>(initialMode());
const tool = ref<Tool>(mode.value === 'record' ? 'record' : mode.value === 'inspect' ? 'text' : 'area');

const nativeCaps = ref<NativeCaptureCapabilities | null>(null);
const monitors = ref<NativeMonitor[]>([]);
const capabilityNotes = computed(() => describeCapabilities(host, nativeCaps.value));
const unavailableNotes = computed(() => capabilityNotes.value.filter((n) => n.status !== 'available'));

/* ── Screenshot options ── */

const shotSource = ref<ShotSource>('area');
const selectedDisplay = ref(1);
const delay = ref(0);
const includePointer = ref(false);
const includeShadow = ref(true);
const hideWindowOnShot = ref(true);
const autoCopyShot = ref(false);
const exportFormat = ref<'png' | 'jpeg' | 'webp'>('png');
const exportQuality = ref(90);
const canTakeShot = computed(() => !can.picture || !!nativeCaps.value?.nativeScreenshot);

/* ── Shared session and takes ── */

const session = useCaptureSession(props.host, props.sink);
const { rec, activePreset, microphone, computer, onlyArea, running, dropping, recordingSaved, dropRecording } = session;
const estMbMin = computed(() =>
  estimatedMbPerMinute(
    activePreset.value.videoBitsPerSecond,
    (microphone.value && !can.microphone ? 1 : 0) + (computer.value && !can.sound ? 1 : 0),
  ),
);

const recentOpen = ref(true);
const panelOpen = ref(true);
const loadingTakes = ref(true);
const query = ref('');
const place = ref('all');
const placeTag = ref('');
const selectedTake = ref('');
const searchBox = useTemplateRef<HTMLInputElement>('searchBox');
const shotStage = useTemplateRef<InstanceType<typeof ShotStage>>('shotStage');
const recordStage = useTemplateRef<InstanceType<typeof RecordStage>>('recordStage');
const inspectStage = useTemplateRef<InstanceType<typeof InspectStage>>('inspectStage');
const markViewRef = useTemplateRef<InstanceType<typeof MarkView>>('markView');

const takes = useTakes(sink, session, {
  openInspect: (file, take, alreadySaved) => {
    panelOpen.value = true;
    void inspectStage.value?.show(file, take, alreadySaved);
  },
  openRecording: (take, file, saved, details) => recordStage.value?.showRecording(take, file, saved, details),
  setInspectMode: () => {
    mode.value = 'inspect';
  },
  closeTray: () => {
    // The library stays in the middle; opening a take only brings its panel forward.
    panelOpen.value = true;
  },
  forgetPicture: (take) => inspectStage.value?.forgetTake(take),
  replacePicture: (take, file) => inspectStage.value?.replaceFile(take, file),
  markPictureSaved: (take) => inspectStage.value?.markSaved(take),
  pictureCanvas: (take) => inspectStage.value?.canvasFor(take) ?? null,
});

const words = useTakeWords(sink, takes);
const searchWords = computed(() => (settings.capture.searchText ? words.words.value : {}));
const deleteWordsOpen = ref(false);

function setCaptureSetting<K extends keyof typeof settings.capture>(key: K, value: (typeof settings.capture)[K]) {
  void saveSettings({ capture: { ...settings.capture, [key]: value } });
}
function toggleSearchText() {
  const next = !settings.capture.searchText;
  setCaptureSetting('searchText', next);
  if (!next && (takes.hasWords() || Object.keys(words.words.value).length > 0)) deleteWordsOpen.value = true;
}
function toggleStoreTitles() {
  setCaptureSetting('storeTitles', !settings.capture.storeTitles);
}
interface CleanPlan {
  days: number;
  items: CaptureCleanupItem[];
  count: number;
  bytes: number;
}
const cleanPlan = ref<CleanPlan | null>(null);
async function chooseCleanAge(days: number) {
  if (!days) {
    cleanPlan.value = null;
    setCaptureSetting('cleanAfterDays', 0);
    return;
  }
  if (!sink.cleanPreview) {
    setCaptureSetting('cleanAfterDays', days);
    return;
  }
  try {
    const plan = await sink.cleanPreview(days);
    const items = plan.items ?? [];
    cleanPlan.value = {
      days,
      items,
      count: plan.count ?? items.length,
      bytes: plan.bytes ?? items.reduce((sum, item) => sum + (item.bytes ?? 0), 0),
    };
  } catch (e) {
    report(e);
  }
}
async function confirmCleanAge() {
  const plan = cleanPlan.value;
  if (!plan) return;
  cleanPlan.value = null;
  setCaptureSetting('cleanAfterDays', plan.days);
  if (sink.clean && plan.items.length) {
    try {
      await sink.clean(plan.days);
    } catch (e) {
      report(e);
    }
  }
  await takes.refreshStorage();
}
async function deleteStoredWords() {
  deleteWordsOpen.value = false;
  if (await words.forgetAll()) notify('Deleted', 'Stored picture words were removed.');
}

const showPicture = (file: OpenedFile, take?: string, alreadySaved = false) => inspectStage.value?.show(file, take, alreadySaved);

/* ── Library places, counts and chosen capture ── */

interface TakeSummary {
  take: string;
  kind: 'screenshot' | 'recording';
  status: string;
  label: string;
  bytes: number;
  title: string;
  tags: string[];
  favourite: boolean;
}
const allTakes = computed<TakeSummary[]>(() => {
  const map = new Map<string, TakeSummary>();
  for (const disk of takes.diskTakes)
    map.set(disk.take, {
      take: disk.take,
      kind: disk.kind,
      status: disk.status,
      label: disk.label || (disk.kind === 'screenshot' ? 'Screenshot' : 'Recording'),
      bytes: disk.bytes ?? 0,
      ...detailsOf(disk),
    });
  for (const item of takes.sessionTakes)
    map.set(item.take, {
      take: item.take,
      kind: item.kind,
      status: item.status,
      label: item.label,
      bytes: item.bytes ?? 0,
      ...detailsOf(item),
    });
  return [...map.values()];
});
const countLabel = computed(() => (allTakes.value.length === 1 ? '1 capture' : `${allTakes.value.length} captures`));
const totalBytes = computed(() => allTakes.value.reduce((sum, item) => sum + (item.bytes || 0), 0));
const spaceUsed = computed(() => takes.storageStatus?.usedBytes ?? totalBytes.value);
const counts = computed<Record<string, number>>(() => {
  const list = allTakes.value;
  return {
    all: list.length,
    pictures: list.filter((item) => item.kind === 'screenshot').length,
    videos: list.filter((item) => item.kind === 'recording').length,
    guides: list.filter((item) => /scroll/i.test(item.label)).length,
    favourites: list.filter((item) => item.favourite).length,
    unsaved: list.filter((item) => item.status !== 'saved').length,
  };
});
const tags = computed(() => tagCounts(allTakes.value));
const chosen = computed(() => allTakes.value.find((item) => item.take === selectedTake.value));
const hasChosen = computed(() => !!chosen.value);

function pickPlace(of: string, tag = ''): void {
  if (tag && placeTag.value === tag) {
    placeTag.value = '';
    return;
  }
  place.value = of;
  placeTag.value = tag;
}
function selectTake(take: string): void {
  selectedTake.value = take;
  panelOpen.value = true;
}
function focusSearch(): void {
  searchBox.value?.focus();
}

/* ── Available tools ── */

const areaOk = computed(() => (nativeCaps.value?.nativeScreenshot ? !!nativeCaps.value.nativeAreaScreenshot : !can.picture));
const windowOk = computed(() => (nativeCaps.value?.nativeScreenshot ? !!nativeCaps.value.nativeWindowScreenshot : !can.picture));
const screenOk = computed(() => (nativeCaps.value?.nativeScreenshot ? !!nativeCaps.value.nativeDisplayScreenshot : !can.picture));

const tools = computed<{ id: Tool; label: string; icon: IconName; hint: string; combo?: string }[]>(() => {
  const list: { id: Tool; label: string; icon: IconName; hint: string; combo?: string; available: boolean }[] = [
    {
      id: 'area',
      label: 'Area',
      icon: 'crop',
      hint: 'Take a picture of an area',
      combo: 'capture-area',
      available: areaOk.value,
    },
    { id: 'window', label: 'Window', icon: 'browser', hint: 'Take a picture of a window', available: windowOk.value },
    { id: 'screen', label: 'Screen', icon: 'desktop', hint: 'Take a picture of the screen', available: screenOk.value },
    { id: 'scrolling', label: 'Scrolling', icon: 'layers', hint: 'Stitch a scrolling page', available: !can.picture },
    { id: 'text', label: 'Text', icon: 'scan-text', hint: 'Read text from a picture', available: true },
    { id: 'colour', label: 'Colour', icon: 'text-colour', hint: 'Pick a colour from a picture', available: true },
    // The capture guide has no engine on this version, so it is not offered.
    { id: 'record', label: 'Record', icon: 'video', hint: 'Record your screen', combo: 'capture-record', available: !can.record },
  ];
  return list.filter((item) => item.available);
});

function chooseTool(id: Tool): void {
  panelOpen.value = true;
  selectedTake.value = '';
  tool.value = id;
  if (id === 'record') {
    mode.value = 'record';
  } else if (id === 'text' || id === 'colour') {
    mode.value = 'inspect';
    if (id === 'colour' && inspectStage.value) inspectStage.value.inspect.tool = 'colour';
  } else if (id === 'scrolling') {
    mode.value = 'screenshot';
    void shotStage.value?.startScrolling();
  } else {
    shotSource.value = id === 'screen' ? 'display' : id;
    mode.value = 'screenshot';
  }
}

watch(mode, (next) => {
  panelOpen.value = true;
  if (next === 'record') {
    tool.value = 'record';
    selectedTake.value = '';
  } else if (next === 'screenshot') {
    if (tool.value !== 'scrolling') tool.value = shotSource.value === 'display' ? 'screen' : shotSource.value;
    selectedTake.value = '';
  } else if (next === 'inspect') {
    if (tool.value !== 'text' && tool.value !== 'colour') tool.value = 'text';
  }
});

/* ── Actions ── */

function newCapture(): void {
  panelOpen.value = true;
  selectedTake.value = '';
  if (mode.value === 'record') {
    if (!can.record && !running.value) recordStage.value?.record();
    return;
  }
  if (mode.value === 'inspect') {
    if (!inspectStage.value?.picture) void inspectStage.value?.inspect.pick();
    return;
  }
  if (tool.value === 'scrolling') {
    void (shotStage.value?.scrollActive ? shotStage.value.addScrollFrame() : shotStage.value?.startScrolling());
    return;
  }
  if (canTakeShot.value) void shotStage.value?.shoot();
}
const newCaptureDisabled = computed(() => {
  if (mode.value === 'record') return !!can.record || running.value;
  if (mode.value === 'screenshot') return !canTakeShot.value;
  return false;
});

const readAfterShot = ref(false);
const activePanel = ref<'none' | 'mark' | 'frame' | 'redact'>('none');
const activeTakeId = ref('');
const activeInitialMarks = ref<string | null>(null);
const frameConfig = ref<FrameConfig>(cloneFrameConfig(DEFAULT_FRAME_CONFIG));
const frameBusy = ref(false);
const redactMode = ref<RedactMode>(DEFAULT_REDACT_MODE);
const redactBoxes = ref<RedactBox[]>([]);
const redactDismissed = ref(false);
const redactBusy = ref(false);

const framePreviewStyle = computed(() => {
  const cfg = frameConfig.value;
  const bg = cfg.bgKind === 'gradient' ? `linear-gradient(90deg, ${cfg.gradient[0]}, ${cfg.gradient[1]})` : cfg.colour;
  const pad = Math.round(cfg.padding * 120);
  const rad = Math.round(cfg.corner * 80);
  return {
    background: bg,
    padding: `${pad}px`,
    borderRadius: '10px',
    innerRadius: cfg.shape === 'ellipse' ? '50%' : `${rad}px`,
    shadow: cfg.shadow ? '0 10px 28px rgba(0,0,0,0.28)' : 'none',
  };
});

async function openMark(take: string) {
  activeTakeId.value = take;
  activeInitialMarks.value = null;
  if (sink.notes) {
    try {
      const saved = await sink.notes(take, 'marks');
      activeInitialMarks.value = saved ? JSON.stringify(saved) : null;
    } catch {
      activeInitialMarks.value = null;
    }
  }
  activePanel.value = 'mark';
}
function openFrame(take: string) {
  activeTakeId.value = take;
  activePanel.value = 'frame';
}
async function openRedact(take: string) {
  activeTakeId.value = take;
  redactBoxes.value = [];
  if (sink.notes) {
    try {
      const saved = (await sink.notes(take, 'marks')) as {
        operations?: { op?: string; areas?: { x: number; y: number; w: number; h: number }[] }[];
      } | null;
      const areas: RedactBox[] = [];
      let idx = 0;
      for (const op of saved?.operations ?? []) {
        if (op.op !== 'obscure' || !Array.isArray(op.areas)) continue;
        for (const a of op.areas) {
          areas.push({
            id: `saved-${idx++}`,
            kind: 'key',
            label: `Area at ${Math.round(a.x)}, ${Math.round(a.y)} (${Math.round(a.w)} × ${Math.round(a.h)} px)`,
            x: a.x,
            y: a.y,
            w: a.w,
            h: a.h,
            selected: true,
          });
        }
      }
      redactBoxes.value = areas;
    } catch {
      redactBoxes.value = [];
    }
  }
  activePanel.value = 'redact';
}
async function saveOrCopyFramed(copy: boolean) {
  const take = activeTakeId.value;
  if (!take || frameBusy.value) return;
  frameBusy.value = true;
  try {
    const { take: sendTake } = await import('@/lib/bridge');
    await sendTake({
      step: 'frame',
      take,
      operation: toFrameOperation(frameConfig.value),
      copy,
    });
    notify(copy ? 'Framed picture copied' : 'Framed picture saved', 'The original capture stays unchanged.', 'info');
  } catch (err) {
    report(err);
  } finally {
    frameBusy.value = false;
  }
}
const activeMarksVersion = computed(() => (activeTakeId.value ? (takes.takeItem(activeTakeId.value)?.marksVersion ?? 0) : 0));
const framePreviewUrl = computed(() => {
  if (!activeTakeId.value) return '';
  const base = mediaUrl(`take/${activeTakeId.value}/picture`);
  return activeMarksVersion.value > 0 ? `${base}?v=${activeMarksVersion.value}` : base;
});

async function flattenHiddenParts() {
  const take = activeTakeId.value;
  if (!take || redactBusy.value) return;
  redactBusy.value = true;
  try {
    const { take: sendTake } = await import('@/lib/bridge');
    const res = (await sendTake({ step: 'flatten', take })) as { marksVersion?: number } | null;
    await takes.refreshMarkedPicture(take, res?.marksVersion);
    words.clearWords(take);
    void takes.refreshStorage();
    redactBoxes.value = [];
    activePanel.value = 'none';
    notify('Hidden parts removed', 'The kept capture, preview and words were replaced without the hidden pixels.', 'info');
  } catch (err) {
    report(err);
  } finally {
    redactBusy.value = false;
  }
}
async function pinTake(take: string) {
  if (!native) return;
  const ok = await nativePinOpen({ take });
  if (!ok) {
    notify('Could not pin capture', 'At most 20 pictures can be pinned at once.', 'error');
  }
}
async function saveTakeMarks(take: string, json: string) {
  if (!sink.note) return;
  try {
    const parsed = JSON.parse(json) as { version: number; width: number; height: number; operations: unknown[] };
    const res = (await sink.note(take, 'marks', parsed)) as { marksVersion?: number } | null;
    await takes.refreshMarkedPicture(take, res?.marksVersion);
    words.clearWords(take);
    void takes.refreshStorage();
    notify('Marks saved', 'Your marks were saved beside this capture.', 'info');
  } catch (err) {
    report(err);
    throw err;
  }
}
async function tryNativeOverlay(overlayMode: string): Promise<boolean> {
  if (!native || (!nativeCaps.value?.nativeScreenRecorder && !nativeCaps.value?.nativeScreenshot)) return false;
  try {
    const tokens = await nativeOverlayOpen({ mode: overlayMode });
    return tokens.length > 0;
  } catch {
    return false;
  }
}
function toggleRedactBox(id: string) {
  redactBoxes.value = redactBoxes.value.map((box) => (box.id === id ? { ...box, selected: !box.selected } : box));
}

function captureSource(source: ShotSource, thenRead = false): void {
  readAfterShot.value = thenRead;
  shotSource.value = source;
  tool.value = source === 'display' ? 'screen' : source;
  mode.value = 'screenshot';
  selectedTake.value = '';
  panelOpen.value = true;
  if (native && !thenRead) {
    const overlayMode = source === 'display' ? 'screen' : source;
    void tryNativeOverlay(overlayMode).then((opened) => {
      if (!opened && canTakeShot.value) void shotStage.value?.shoot();
    });
    return;
  }
  if (canTakeShot.value) void shotStage.value?.shoot();
}
function startScrollingCapture(): void {
  mode.value = 'screenshot';
  tool.value = 'scrolling';
  selectedTake.value = '';
  panelOpen.value = true;
  void shotStage.value?.startScrolling();
}
function openPicture(): void {
  mode.value = 'inspect';
  panelOpen.value = true;
  void inspectStage.value?.inspect.pick();
}
function chosenId(): string {
  return inspectStage.value?.picture?.take || selectedTake.value || rec.result?.take || '';
}
function saveChosen(): void {
  const p = inspectStage.value?.picture;
  if (mode.value === 'inspect' && p) {
    void inspectStage.value?.inspect.savePictureFormatted();
    return;
  }
  const id = chosenId();
  if (id) void takes.saveTake(id);
}
function copyChosen(): void {
  const p = inspectStage.value?.picture;
  if (mode.value === 'inspect' && p?.take) {
    void takes.copyTake(p.take, false);
    return;
  }
  const id = chosenId();
  if (id) void takes.copyTake(id, chosen.value?.kind === 'recording');
}
function discardChosen(): void {
  const p = inspectStage.value?.picture;
  if (mode.value === 'inspect' && p) {
    inspectStage.value?.inspect.forgetPicture(true);
    return;
  }
  const id = chosenId();
  if (id) takes.askDiscard(id);
}

function startRecording(): void {
  mode.value = 'record';
  panelOpen.value = true;
  if (!running.value && !can.record) recordStage.value?.record();
}
function stopRecording(): void {
  if (rec.phase === 'recording' || rec.phase === 'paused') void session.handleAction('stop');
  else if (rec.phase === 'countdown') void session.handleAction('toggle-recording');
}
function togglePause(): void {
  void session.handleAction('toggle-pause');
}

const menus = computed<Record<string, readonly MenuEntry[]>>(() => {
  const id = chosenId();
  const recording = rec.phase === 'recording' || rec.phase === 'paused';
  const picture = inspectStage.value?.picture;
  return {
    File: [
      { label: 'New capture', icon: 'plus', run: newCapture, disabled: newCaptureDisabled.value },
      { label: 'Open a picture…', icon: 'image', run: openPicture },
      { label: 'Save chosen capture…', icon: 'save', run: saveChosen, disabled: !id && !picture, divide: true },
      { label: 'Copy chosen capture', icon: 'copy', run: copyChosen, disabled: !id && !picture },
      { label: 'Discard chosen capture', icon: 'trash', run: discardChosen, disabled: !id && !picture },
    ],
    Edit: [
      {
        label: 'Annotate or redact',
        icon: 'pen',
        run: () => {
          if (picture) void inspectStage.value?.inspect.edit('mark');
        },
        disabled: !picture,
      },
      {
        label: 'Crop',
        icon: 'crop',
        run: () => {
          if (picture) void inspectStage.value?.inspect.edit('crop');
        },
        disabled: !picture,
      },
      {
        label: 'Read text',
        icon: 'scan-text',
        run: () => inspectStage.value?.inspect.read(),
        disabled: !picture || inspectStage.value?.inspect.reading,
      },
      {
        label: takes.metaOf(selectedTake.value).favourite ? 'Remove from favourites' : 'Add to favourites',
        icon: 'star',
        checked: takes.metaOf(selectedTake.value).favourite,
        run: () => takes.toggleFavourite(selectedTake.value),
        disabled: !hasChosen.value,
      },
    ],
    Capture: [
      {
        label: 'Take a screen picture',
        icon: 'crop',
        keys: label(combo('capture-shot')),
        run: () => captureSource(shotSource.value),
        disabled: !canTakeShot.value,
      },
      {
        label: 'Capture area',
        icon: 'crop',
        keys: label(combo('capture-area')),
        run: () => captureSource('area'),
        disabled: !canTakeShot.value,
      },
      { label: 'Capture window', icon: 'browser', run: () => captureSource('window'), disabled: !canTakeShot.value },
      { label: 'Capture screen', icon: 'desktop', run: () => captureSource('display'), disabled: !canTakeShot.value },
      { label: 'Scrolling capture', icon: 'layers', run: startScrollingCapture, disabled: !canTakeShot.value, divide: true },
      { label: 'Inspect a picture…', icon: 'search', run: openPicture },
    ],
    Record: [
      {
        label: recording ? 'Stop recording' : 'Start recording',
        icon: recording ? 'stop' : 'video',
        keys: label(combo('capture-record')),
        run: recording ? stopRecording : startRecording,
        disabled: !recording && !!can.record,
      },
      {
        label: rec.phase === 'paused' ? 'Resume recording' : 'Pause recording',
        icon: rec.phase === 'paused' ? 'play' : 'pause',
        keys: label(combo('capture-pause')),
        run: togglePause,
        disabled: !recording,
      },
      {
        label: 'Record only an area',
        icon: 'crop',
        checked: onlyArea.value,
        run: () => (onlyArea.value = !onlyArea.value),
        disabled: !!can.area || recording || running.value,
      },
      {
        label: 'Record computer sound',
        icon: 'speaker',
        checked: computer.value,
        run: () => (computer.value = !computer.value),
        disabled: !!can.sound || recording || running.value,
      },
      {
        label: 'Record the microphone',
        icon: 'mic',
        checked: microphone.value,
        run: () => (microphone.value = !microphone.value),
        disabled: !!can.microphone || recording || running.value,
      },
      {
        label: 'Mute microphone',
        icon: 'mic-off',
        keys: label(combo('capture-mute')),
        run: () => void session.handleAction('toggle-mic'),
        disabled: !recording && rec.phase !== 'idle',
      },
    ],
    View: [
      { label: 'Captures side panel', checked: panelOpen.value, run: () => (panelOpen.value = !panelOpen.value) },
      { label: 'Capture library', checked: recentOpen.value, run: () => (recentOpen.value = !recentOpen.value) },
      { label: 'Search captures', icon: 'search', run: focusSearch },
      { label: 'Search text in pictures', checked: settings.capture.searchText, run: toggleSearchText },
      { label: 'Store window titles', checked: settings.capture.storeTitles, run: toggleStoreTitles },
      {
        label: 'Clean up captures after',
        divide: true,
        items: [
          { label: 'Never', checked: settings.capture.cleanAfterDays === 0, run: () => void chooseCleanAge(0) },
          { label: '7 days', checked: settings.capture.cleanAfterDays === 7, run: () => void chooseCleanAge(7) },
          { label: '30 days', checked: settings.capture.cleanAfterDays === 30, run: () => void chooseCleanAge(30) },
          { label: '90 days', checked: settings.capture.cleanAfterDays === 90, run: () => void chooseCleanAge(90) },
        ],
      },
      { label: 'All captures', checked: !placeTag.value && place.value === 'all', run: () => pickPlace('all'), divide: true },
      { label: 'Unsaved captures', checked: place.value === 'unsaved', run: () => pickPlace('unsaved') },
      { label: 'Favourites', checked: place.value === 'favourites', run: () => pickPlace('favourites') },
    ],
  };
});

const panelTitle = computed(() => {
  if (mode.value === 'inspect') return inspectStage.value?.picture ? 'Chosen picture' : 'Inspect & annotate';
  if (mode.value === 'record') return running.value ? 'Recording' : rec.result ? 'Recorded take' : 'Record video';
  if (hasChosen.value) return 'Chosen capture';
  return 'New capture';
});

const recordingLabel = computed(() => {
  if (rec.phase === 'recording') return 'Recording';
  if (rec.phase === 'paused') return 'Paused';
  if (rec.phase === 'countdown') return 'Starting soon';
  if (rec.phase === 'asking' || rec.phase === 'choosing') return 'Choosing what to share';
  if (rec.phase === 'starting') return 'Starting…';
  if (rec.phase === 'saving') return 'Finishing…';
  if (rec.phase === 'done') return 'Recorded';
  if (rec.phase === 'recoverable') return 'Needs attention';
  return 'Not recording';
});
const showRecordingTime = computed(() => ['recording', 'paused', 'saving', 'done'].includes(rec.phase));

const summaryText = computed(() => {
  if (mode.value === 'screenshot') {
    const source = shotSource.value === 'area' ? 'Area' : shotSource.value === 'window' ? 'Window' : 'Display';
    return `${source} · ${delay.value ? `${delay.value} s delay` : 'Immediate'} · ${exportFormat.value.toUpperCase()}`;
  }
  if (mode.value === 'record') {
    return `${activePreset.value.name} (${activePreset.value.summary}) · Mic ${microphone.value && !can.microphone ? 'on' : 'off'} · Computer audio ${computer.value && !can.sound ? 'on' : 'off'} · ~${estMbMin.value} MB/min`;
  }
  const p = inspectStage.value?.picture;
  return p ? `${p.file.name} · ${p.full[0]} × ${p.full[1]} px` : 'No picture open';
});

/* ── Lifecycle & authoritative session action routing ── */

function afterShot() {
  mode.value = 'inspect';
  if (!readAfterShot.value) return;
  readAfterShot.value = false;
  if (inspectStage.value) void inspectStage.value.inspect.read();
}

function handleCaptureAction(action: string) {
  if (session.handleAction(action)) return;
  if (action === 'take-screenshot') {
    readAfterShot.value = false;
    mode.value = 'screenshot';
    void shotStage.value?.shoot();
  } else if (action === 'capture-area' || action === 'capture-same-area') {
    captureSource('area');
  } else if (action === 'capture-window') {
    captureSource('window');
  } else if (action === 'capture-screen') {
    captureSource('display');
  } else if (action === 'capture-text') {
    captureSource('area', true);
  } else if (action === 'start-recording' || action === 'toggle-recording') {
    mode.value = 'record';
    if (!running.value) recordStage.value?.record();
  }
}

let stopActionListen: (() => void) | undefined;
let stopCardListen: (() => void) | undefined;

onMounted(async () => {
  stopActionListen = registerCaptureOwner(props.id, handleCaptureAction, {
    session: () => rec.sessionId,
    live: () => running.value,
    visible: () => activeId.value === props.id,
  });
  if (native) {
    nativeCaps.value = await nativeCaptureCapabilities();
    monitors.value = await nativeCaptureMonitors();
    const { listen: tauriListen } = await import('@tauri-apps/api/event');
    stopCardListen = await tauriListen<{ action?: string; take?: string }>('capture-card-action', ({ payload }) => {
      const take = payload?.take;
      if (!take) return;
      if (payload.action === 'mark') openMark(take);
      else if (payload.action === 'pin') void pinTake(take);
      else if (payload.action === 'text') {
        const found = takes.sessionTakes.find((item) => item.take === take);
        if (found) {
          takes.openTake(found);
          mode.value = 'inspect';
          readAfterShot.value = true;
        }
      }
    });
  }
  void takes.refreshStorage().finally(() => (loadingTakes.value = false));
  const cleanDays = settings.capture.cleanAfterDays;
  if ([7, 30, 90].includes(cleanDays) && sink.clean) {
    void sink
      .clean(cleanDays)
      .then(() => takes.refreshStorage())
      .catch(() => undefined);
  }
});

unsaved.set(
  props.id,
  () =>
    running.value ||
    (rec.phase === 'done' && !recordingSaved.value) ||
    takes.sessionTakes.some((t) => t.status !== 'saved') ||
    (!!inspectStage.value?.picture?.take && !inspectStage.value.pictureSaved),
);

onBeforeUnmount(() => {
  stopActionListen?.();
  stopCardListen?.();
  for (const t of takes.sessionTakes) {
    if (t.status === 'saved' && !takes.handed.has(t.take)) {
      void sink.drop(t.take).catch(() => undefined);
    }
  }
});
</script>

<template>
  <section class="capture-workspace" :class="`mode-${mode}`" data-studio="capture" aria-label="Capture &amp; Record">
    <StudioHeader kind="capture" name="Capture &amp; Record" :state="countLabel" :menus="menus">
      <template #center>
        <SegmentedControl
          v-model="mode"
          label="Capture mode"
          named
          :options="[
            { value: 'screenshot', label: 'Screenshot', icon: 'image' },
            { value: 'record', label: 'Record video', icon: 'video' },
            { value: 'inspect', label: 'Inspect & annotate', icon: 'highlight' },
          ]"
        />
      </template>
      <template #actions>
        <input
          ref="searchBox"
          v-model="query"
          type="search"
          class="input filter"
          aria-label="Search captures"
          placeholder="Search captures"
          maxlength="512"
        />
        <button
          type="button"
          class="btn quiet"
          :aria-label="takes.unsavedCount ? `Recent captures, ${takes.unsavedCount} not saved` : 'Recent captures'"
          title="Recent captures"
          data-testid="recent-toggle"
          :aria-expanded="recentOpen"
          @click="recentOpen = !recentOpen"
        >
          <AppIcon name="history" :size="18" /><span class="bar-word">Recent</span
          ><span v-if="takes.unsavedCount" class="badge num">{{ takes.unsavedCount }}</span>
        </button>
        <button type="button" class="btn primary" :disabled="newCaptureDisabled" @click="newCapture">
          <AppIcon name="plus" :size="16" />New capture
        </button>
      </template>
      <template #toolbar>
        <ToolRow>
          <ToolGroup :rank="0">
            <ToolButton
              v-for="item in tools"
              :key="item.id"
              :name="item.label"
              :icon="item.icon"
              :hint="item.hint"
              :combo="item.combo"
              :on="tool === item.id"
              @click="chooseTool(item.id)"
            >
              <span class="bar-word">{{ item.label }}</span>
            </ToolButton>
          </ToolGroup>
          <ToolGroup :rank="0">
            <ShotOptions
              v-show="mode === 'screenshot'"
              inline
              v-model:shot-source="shotSource"
              v-model:selected-display="selectedDisplay"
              v-model:delay="delay"
              v-model:include-pointer="includePointer"
              v-model:include-shadow="includeShadow"
              v-model:hide-window-on-shot="hideWindowOnShot"
              v-model:auto-copy-shot="autoCopyShot"
              v-model:export-format="exportFormat"
              :monitors="monitors"
              :native-caps="nativeCaps"
              :unavailable-notes="unavailableNotes"
              :can-take-shot="canTakeShot"
              :shooting="!!shotStage?.shooting"
              @shoot="shotStage?.shoot()"
            />
            <RecordOptions
              v-show="mode === 'record'"
              inline
              :host="props.host"
              :sink="props.sink"
              :can="can"
              :est-mb-min="estMbMin"
              :unavailable-notes="unavailableNotes"
            />
            <span v-if="mode === 'inspect'" class="muted tool-hint">
              {{ tool === 'text' ? 'Read text from the open picture' : 'Pick a colour from the open picture' }}
            </span>
          </ToolGroup>
        </ToolRow>
      </template>
    </StudioHeader>
    <span class="sr" data-testid="status-summary">{{ summaryText }}</span>

    <div class="regions" :class="{ 'no-side': !panelOpen }">
      <CapturePlaces class="places" :current="place" :tag="placeTag" :counts="counts" :tags="tags" @pick="pickPlace" />
      <div class="middle">
        <InspectStage
          ref="inspectStage"
          v-show="mode === 'inspect'"
          class="inspect-stage"
          :sink="sink"
          :takes="takes"
          :export-format="exportFormat"
          :export-quality="exportQuality"
          :files="props.files"
          @inspect="mode = 'inspect'"
        />
        <div v-show="mode !== 'inspect'" class="library-wrap">
          <RecentTray
            v-model:open="recentOpen"
            :takes="takes"
            :of="place"
            :tag="placeTag"
            :query="query"
            :words="searchWords"
            :selected="selectedTake"
            :loading="loadingTakes"
            @select="selectTake"
          />
        </div>
      </div>

      <SidePanel
        v-show="panelOpen"
        class="side-panel"
        :title="panelTitle"
        :auto-focus="false"
        :reset-on-title="false"
        @close="panelOpen = false"
      >
        <InspectOptions
          v-if="inspectStage"
          v-show="mode === 'inspect'"
          :inspect="inspectStage.inspect"
          :takes="takes"
          @capture-again="mode = 'screenshot'"
        />
        <RecordStage
          ref="recordStage"
          v-show="mode === 'record'"
          :id="props.id"
          :host="props.host"
          :sink="props.sink"
          :can="can"
          :takes="takes"
          @record-mode="mode = 'record'"
        />
        <ChosenCapture
          v-if="hasChosen"
          v-show="mode !== 'inspect' && mode !== 'record'"
          :takes="takes"
          :take="selectedTake"
          :can-pin="native"
          @mark="openMark"
          @frame="openFrame"
          @redact="openRedact"
          @pin="pinTake"
        />
        <ShotStage
          ref="shotStage"
          v-show="mode === 'screenshot' && !hasChosen"
          :host="host"
          :sink="sink"
          :can="can"
          :native-caps="nativeCaps"
          :shot-source="shotSource"
          :selected-display="selectedDisplay"
          :delay="delay"
          :include-pointer="includePointer"
          :include-shadow="includeShadow"
          :hide-window-on-shot="hideWindowOnShot"
          :auto-copy-shot="autoCopyShot"
          :can-take-shot="canTakeShot"
          :takes="takes"
          :show="showPicture"
          @inspect="afterShot"
        />
      </SidePanel>
    </div>

    <NoticeLine
      v-if="takes.undoOffer"
      class="undo-line"
      tone="info"
      data-testid="undo-discard"
      :message="takes.undoOffer.message"
      :action="{ label: 'Undo', run: () => void takes.undoDiscard() }"
    />

    <StatusBar>
      <span class="row status-facts">
        <span class="clip" role="status">{{ countLabel }}</span>
        <span class="clip muted num" data-testid="space-used">{{ bytes(spaceUsed) }} used</span>
      </span>
      <template #right>
        <span v-if="recordingLabel !== 'Not recording'" class="row recording-state">
          <span class="dot" :class="rec.phase" aria-hidden="true" />
          <span>{{ recordingLabel }}</span>
          <RecordingTime v-if="showRecordingTime" :ms="rec.elapsed" label="Recording time" />
        </span>
        <span v-else class="muted">Not recording</span>
      </template>
    </StatusBar>

    <ModalDialog v-if="activePanel === 'mark' && activeTakeId" title="Mark capture" wide @close="markViewRef?.requestClose()">
      <MarkView
        ref="markView"
        :take="activeTakeId"
        :initial-marks="activeInitialMarks"
        :save-marks="saveTakeMarks"
        @close="activePanel = 'none'"
      />
    </ModalDialog>
    <ModalDialog v-if="activePanel === 'frame' && activeTakeId" title="Frame & background" @close="activePanel = 'none'">
      <div class="frame-live-wrap" data-testid="frame-live-preview">
        <div
          class="frame-live-bg"
          :style="{
            background: framePreviewStyle.background,
            padding: framePreviewStyle.padding,
            borderRadius: framePreviewStyle.borderRadius,
          }"
        >
          <img
            :src="framePreviewUrl"
            alt="Framed capture preview"
            class="frame-live-img"
            :style="{ borderRadius: framePreviewStyle.innerRadius, boxShadow: framePreviewStyle.shadow }"
          />
        </div>
        <div class="row frame-actions">
          <button type="button" class="btn primary" :disabled="frameBusy" @click="void saveOrCopyFramed(false)">
            Save framed…
          </button>
          <button type="button" class="btn" :disabled="frameBusy" @click="void saveOrCopyFramed(true)">Copy framed</button>
        </div>
      </div>
      <FramePanel v-model="frameConfig" :can-sample-fill="false" />
    </ModalDialog>
    <ModalDialog v-if="activePanel === 'redact' && activeTakeId" title="Hide private data" @close="activePanel = 'none'">
      <RedactPanel
        :boxes="redactBoxes"
        :mode="redactMode"
        :notice-dismissed="redactDismissed"
        :can-remove-permanently="redactBoxes.length > 0 && !redactBusy"
        @update:mode="redactMode = $event"
        @toggle-box="toggleRedactBox"
        @dismiss-notice="redactDismissed = true"
        @remove-permanently="void flattenHiddenParts()"
        @scan="openMark(activeTakeId)"
      />
    </ModalDialog>
    <ModalDialog v-if="dropping" title="Discard this recording?" @close="dropping = false">
      <p class="muted">What was recorded so far will be deleted.</p>
      <div class="actions">
        <button type="button" class="btn danger" @click="dropRecording">Discard it</button>
        <button type="button" class="btn primary" autofocus @click="dropping = false">Keep recording</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="takes.discardTarget" title="Discard this capture?" @close="takes.discardTarget = null">
      <p class="muted">Only this capture is deleted. Other unsaved captures stay where they are.</p>
      <div class="actions">
        <button type="button" class="btn danger" @click="takes.confirmDiscardTarget">Discard it</button>
        <button type="button" class="btn primary" autofocus @click="takes.discardTarget = null">Keep it</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="cleanPlan" title="Remove old captures?" @close="cleanPlan = null">
      <p class="muted">
        <template v-if="cleanPlan.count">
          {{ plural(cleanPlan.count, 'capture') }} older than {{ plural(cleanPlan.days, 'day') }} ({{ bytes(cleanPlan.bytes) }})
          will be removed. Favourites, unsaved recordings and captures in use stay.
        </template>
        <template v-else>
          No captures are older than {{ plural(cleanPlan.days, 'day') }}. Favourites, unsaved recordings and captures in use stay.
        </template>
      </p>
      <ul v-if="cleanPlan.items.length" class="cleanup-list scroll">
        <li v-for="item in cleanPlan.items.slice(0, 20)" :key="item.take" class="row">
          <span class="clip grow">{{ item.title || (item.kind === 'recording' ? 'Recording' : 'Screenshot') }}</span>
          <span v-if="item.bytes" class="muted num">{{ bytes(item.bytes) }}</span>
        </li>
        <li v-if="cleanPlan.items.length > 20" class="muted">and {{ cleanPlan.items.length - 20 }} more</li>
      </ul>
      <div class="actions">
        <button type="button" class="btn quiet" @click="cleanPlan = null">Keep captures</button>
        <button type="button" class="btn danger" data-testid="confirm-cleanup" @click="confirmCleanAge">
          {{ cleanPlan.count ? 'Remove old captures' : 'Save setting' }}
        </button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="deleteWordsOpen" title="Delete stored words?" @close="deleteWordsOpen = false">
      <p class="muted">Search text in pictures is off. Delete the words saved from your pictures?</p>
      <div class="actions">
        <button type="button" class="btn quiet" @click="deleteWordsOpen = false">Keep words</button>
        <button type="button" class="btn danger" data-testid="delete-words" @click="deleteStoredWords">
          Delete stored words
        </button>
      </div>
    </ModalDialog>
  </section>
</template>

<style scoped>
.capture-workspace {
  container-type: inline-size;
  display: flex;
  flex: 1;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  min-width: 0;
  background: var(--canvas);
}
.filter {
  max-width: 220px;
  min-width: 0;
  width: clamp(120px, 15vw, 220px);
}
.tool-hint {
  padding: 0 8px;
  font-size: 12px;
  white-space: nowrap;
}
.undo-line {
  margin: 0 var(--gap-3);
}
.frame-live-wrap {
  display: grid;
  gap: var(--gap-2);
  margin-bottom: var(--gap-3);
}
.frame-live-bg {
  display: grid;
  place-items: center;
  max-height: 220px;
  overflow: hidden;
}
.frame-live-img {
  display: block;
  max-width: 100%;
  max-height: 180px;
  object-fit: contain;
}
.frame-actions {
  justify-content: flex-end;
  gap: var(--gap-2);
}
.cleanup-list {
  display: grid;
  gap: var(--gap-1);
  max-height: 180px;
  margin: var(--gap-2) 0;
  padding: 0;
  font-size: 13px;
  list-style: none;
}
.cleanup-list li {
  gap: var(--gap-3);
  min-width: 0;
}
.regions {
  display: grid;
  flex: 1;
  min-height: 0;
  min-width: 0;
  grid-template-columns: 196px minmax(0, 1fr) 300px;
  animation: appear var(--slow) var(--ease);
}
.regions.no-side {
  grid-template-columns: 196px minmax(0, 1fr);
}
.regions.no-side .side-panel {
  display: none;
}
@keyframes appear {
  from {
    opacity: 0.72;
  }
  to {
    opacity: 1;
  }
}
@media (prefers-reduced-motion: reduce) {
  .regions {
    animation: none;
  }
}
.places {
  min-height: 0;
}
.middle {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}
.library-wrap {
  display: flex;
  flex: 1;
  min-height: 0;
  min-width: 0;
}
.inspect-stage {
  flex: 1;
  min-height: 0;
  min-width: 0;
}
.regions > .side-panel {
  width: 100%;
  min-height: 0;
  display: flex;
}
.regions > .side-panel :deep(.scroll) {
  flex: 1;
  min-height: 0;
}
.status-facts {
  gap: 12px;
}
.recording-state {
  gap: 6px;
}
.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--muted);
  display: inline-block;
}
.dot.recording {
  background: var(--danger);
}
.dot.paused {
  background: var(--warn);
}
.badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 18px;
  margin-inline-start: 4px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--tint);
  color: var(--tint-ink);
  font-size: 11px;
  font-weight: 600;
}
@container (max-width: 1180px) {
  .filter {
    width: 128px;
  }
  .capture-workspace :deep(.studio-head .seg .bar-word),
  .capture-workspace :deep(.studio-head .main-actions .bar-word) {
    display: none;
  }
  .capture-workspace :deep(.studio-head .seg) {
    gap: 0;
  }
  .capture-workspace :deep(.studio-head .seg > button) {
    padding: 0 8px;
  }
  .capture-workspace :deep(.studio-head .titles button) {
    padding-inline: 5px;
  }
  .mode-record :deep(.tool-row .bar-word) {
    display: none;
  }
}
@container (max-width: 980px) {
  .regions {
    grid-template-columns: 168px minmax(0, 1fr) 256px;
  }
  .regions.no-side {
    grid-template-columns: 168px minmax(0, 1fr);
  }
}
@container (max-width: 760px) {
  .regions,
  .regions.no-side {
    grid-template-columns: minmax(0, 1fr);
  }
  .places {
    display: none;
  }
  .regions > .side-panel {
    display: none;
  }
}
</style>
