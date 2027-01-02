<script setup lang="ts">
/** Any form tool: files on the left, settings and the result on the right. */
import { computed, defineAsyncComponent, nextTick, useId, useTemplateRef, onMounted, onUnmounted, ref, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PdfTask } from '@/lib/pdfTask';
import ModalDialog from '@/components/ModalDialog.vue';
import AppIcon from '@/components/AppIcon.vue';
import BesideFiles from '@/components/BesideFiles.vue';
import SendTo from '@/components/work/SendTo.vue';
import FileList from '@/components/FileList.vue';
import MergePages from '@/components/MergePages.vue';
import PdfBeforeAfter from '@/components/PdfBeforeAfter.vue';
import ResultPreview from '@/components/ResultPreview.vue';
import SavedSettings from '@/components/SavedSettings.vue';
import SizeReport from '@/components/SizeReport.vue';
import TrackPlan from '@/components/TrackPlan.vue';
import SplitPreview from '@/components/SplitPreview.vue';
import ResultPanel from '@/components/ResultPanel.vue';
import ToolField from '@/components/ToolField.vue';
import { call } from '@/lib/bridge';
import { copyConflicts, copyProblem } from '@/lib/media';
import { videoControlKeys } from '@/lib/videoStudio';
import { audioControlKeys } from '@/lib/audioStudio';
import { settingsAt } from '@/lib/components';
import { describe } from '@/lib/describe';
import { exact, plural, stem } from '@/lib/format';
import {
  capabilities,
  documents,
  activeId,
  compressResult,
  sourceProblem,
  editedImage,
  notify,
  dropJob,
  ended,
  finished,
  firstValues,
  jobs,
  openTool,
  rememberClips,
  rememberLanguages,
  report,
  running,
  settings,
  show,
  tabs,
  track,
  underWay,
  unsaved,
} from '@/lib/store';
import { signAllowed } from '@/lib/navigate';
import {
  buildMergePlan,
  expectedMergePages,
  hasCustomSelections,
  isExpandablePdf,
  pageSelectionSummary,
  type MergePageSlot,
} from '@/lib/mergePages';
import { asked as sizeAsk, largestChangePage, sourceOfOutput, ways, type Way } from '@/lib/size';
import { toolById, problems, type Tool, type Values } from '@/lib/tools';
const ClipPreview = defineAsyncComponent(() => import('@/components/ClipPreview.vue'));
import { MEDIA_HISTORY_BYTES } from '@/lib/mediaHistory';
import { mediaProject, readMediaProject } from '@/lib/studioProject';
const StudioProject = defineAsyncComponent(() => import('@/components/StudioProject.vue'));
const MediaHeader = defineAsyncComponent(() => import('@/components/MediaHeader.vue'));
const VideoControls = defineAsyncComponent(() => import('@/components/VideoControls.vue'));
const AudioControls = defineAsyncComponent(() => import('@/components/AudioControls.vue'));
const props = defineProps<{
  id: string;
  tool: Extract<Tool, { view: 'form' }>;
  files: OpenedFile[];
  values: Values;
  dock?: PdfTask;
}>();
const splitMode = ref(props.tool.id);
const tool = computed(() => {
  const other = splitMode.value !== props.tool.id && toolById(splitMode.value);
  return other && other.view === 'form' ? other : props.tool;
});
const splitChoice = computed(() => ['split', 'extract'].includes(tool.value.id));
const session = computed(() => props.dock && documents.value.find((t) => t.id === props.id)?.session);

const splitReady = ref(false);
const saving = ref(false);
const changed = ref(false);
const pendingLeave = ref<(() => void) | null>(null);
const splitSettings = new Map<string, Values>();
function switchSplit(id: string) {
  const other = toolById(id);
  if (!other || other.view !== 'form' || id === tool.value.id) return;
  const old = values.value;
  splitSettings.set(tool.value.id, old);
  const initial = firstValues(other.fields);
  if (id === 'extract') {
    initial.pages = old.by === 'ranges' ? String(old.ranges).replaceAll(';', ',') : String(props.values.pages ?? 'all');
  } else if (old.pages && old.pages !== 'all') {
    initial.by = 'ranges';
    initial.ranges = String(old.pages).split(',').join('; ');
  }
  splitMode.value = id;
  values.value = splitSettings.get(id) ?? initial;
  tried.value = false;
}
function selectPage(pages: number[]) {
  const multiple = tool.value.id === 'split';
  if (multiple) values.value.by = 'ranges';
  values.value[multiple ? 'ranges' : 'pages'] = pages.map((n) => n + 1).join(multiple ? '; ' : ', ');
}
function compression(target: boolean) {
  values.value.preset = target ? 'target' : 'screen';
  if (!target) values.value.limit = null;
}

const files = ref<OpenedFile[]>([...props.files]),
  values = ref({ ...firstValues(tool.value.fields), ...props.values }),
  job = ref(''),
  tried = ref(false),
  starting = ref(false),
  extra = ref<OpenedFile | null>(null),
  beside = ref<OpenedFile[]>([]),
  advanced = ref(false);
const requested = typeof values.value.$focus === 'string' ? values.value.$focus : '';
delete values.value.$focus;
const usable = computed(() => files.value.filter((f) => f.handle && !f.error));
watch(
  () => usable.value[0]?.handle,
  () => {
    if (!splitChoice.value) return;
    if (values.value.keep) values.value.keep = '';
    const previous = splitSettings.get('split');
    if (previous?.keep) previous.keep = '';
  },
);
const omitted = computed(() => files.value.filter((f) => !f.handle || f.error));
const leftOut = ref<OpenedFile[]>([]);
const excluded = computed(() => (job.value ? leftOut.value : omitted.value));
const root = useTemplateRef<HTMLElement>('root');
function afterPick(trigger: HTMLElement) {
  if (!usable.value.length) return;
  void nextTick(() => {
    if (activeId.value !== props.id || (document.activeElement !== document.body && document.activeElement !== trigger)) return;
    root.value
      ?.querySelector<HTMLElement>(
        'form [aria-invalid=true],form select:enabled,form button[type=submit]:enabled,form input:enabled',
      )
      ?.focus();
  });
}
const nextPdf = computed(() => {
  const s = jobs.get(job.value);
  if (
    tool.value.id !== 'images-to-pdf' ||
    stale.value ||
    excluded.value.length ||
    outputs.value.length !== 1 ||
    s?.state !== 'completed' ||
    !s.items.every((i) => i.state === 'completed')
  )
    return;
  const o = outputs.value[0];
  return o?.facts.pages && /\.pdf$/i.test(o.name) ? o : undefined;
});
function compress(handle: string) {
  void compressResult(handle, () => activeId.value === props.id && nextPdf.value?.handle === handle);
}
function openMediaProject(data: string) {
  const restored = readMediaProject(tool.value.fields, data);
  if (!restored) return false;
  if (2 * JSON.stringify(values.value).length > MEDIA_HISTORY_BYTES) return 'tooLarge';
  values.value = restored;
  return true;
}
const media = computed(() => tool.value.group === 'Video Tools' || tool.value.group === 'Audio Tools');
const video = computed(() => tool.value.id === 'convert-video');
const converting = computed(() => video.value || tool.value.id === 'convert-audio');
// Dragging may replace the whole form repeatedly. Keep each drag as a single Undo.
let serial = 0;
const gesture = ref(0);
function startGesture(e: PointerEvent) {
  gesture.value =
    media.value && e.target instanceof Element && e.target.closest('input[type="range"],[role="slider"]') ? ++serial : 0;
}
function endGesture() {
  const active = gesture.value;
  if (active)
    void nextTick(() => {
      if (gesture.value === active) gesture.value = 0;
    });
}
const library = ref(props.files.length > 1);
const focusMode = ref(false);
const fileList = useTemplateRef<InstanceType<typeof FileList>>('fileList');
const mediaForm = useId();
const conflicts = computed(() => (video.value ? copyConflicts(tool.value.fields, values.value) : []));
const previousQuality = ref('balanced');
watch(
  () => values.value.preset,
  (next, previous) => {
    if (next === 'original' && typeof previous === 'string' && previous !== 'original') previousQuality.value = previous;
  },
);
function clearEdits() {
  const clean = firstValues(tool.value.fields);
  const old = values.value;
  for (const f of tool.value.fields) {
    if (!f.when || f.when(old) || f.key === 'markers' || /^(mail|chat)/.test(f.key)) clean[f.key] = old[f.key]!;
  }
  values.value = clean;
}
const merging = computed(() => tool.value.id === 'merge');
const mergeSelections = ref<Record<string, MergePageSlot[]>>({});
const expandedMerge = ref<string[]>([]);
const expandedMergeFiles = computed(() =>
  merging.value ? usable.value.filter((f) => isExpandablePdf(f) && expandedMerge.value.includes(f.handle)) : [],
);
const mergeCustom = computed(() => merging.value && hasCustomSelections(usable.value, mergeSelections.value));
const mergePageCount = computed(() =>
  merging.value ? expectedMergePages(usable.value, mergeSelections.value, values.value.even === true) : 0,
);
function toggleMergePages(handle: string) {
  expandedMerge.value = expandedMerge.value.includes(handle)
    ? expandedMerge.value.filter((h) => h !== handle)
    : [...expandedMerge.value, handle];
}
function collapseMergePages(handle: string) {
  expandedMerge.value = expandedMerge.value.filter((h) => h !== handle);
}
function resetMergePages() {
  mergeSelections.value = {};
}
function mergeFileSummary(file: OpenedFile) {
  return pageSelectionSummary(file, mergeSelections.value[file.handle]);
}
watch(usable, (list) => {
  if (!merging.value) return;
  const keep = new Set(list.map((f) => f.handle));
  if (expandedMerge.value.some((h) => !keep.has(h))) {
    expandedMerge.value = expandedMerge.value.filter((h) => keep.has(h));
  }
  const staleHandles = Object.keys(mergeSelections.value).filter((h) => !keep.has(h));
  if (staleHandles.length) {
    const next = { ...mergeSelections.value };
    for (const h of staleHandles) delete next[h];
    mergeSelections.value = next;
  }
});
const has = (key: string) => tool.value.fields.some((f) => f.key === key);
const index = ref(0);
const current = computed(() => usable.value[index.value]);
const clipResult = computed(() => (job.value && !stale.value ? jobs.get(job.value)?.items[index.value]?.outputs[0] : undefined));
/** Pictures and subtitles taken from a video are looked at like pages, not played. */
const taken = computed(() => /\.(jpg|png|srt|vtt)$/i.test(clipResult.value?.name ?? ''));
watch(files, (next, before) => {
  if (media.value && next.length > 1 && next.length > before.length) library.value = true;
  const previous = media.value && before.filter((f) => f.handle && !f.error)[index.value];
  index.value = previous
    ? Math.max(
        0,
        usable.value.findIndex((f) => f.handle === previous.handle),
      )
    : 0;
  const tab = tabs.find((t) => t.id === props.id);
  if (tab?.kind === 'tool' && tool.value.id !== 'command') {
    const list = usable.value;
    tab.title = list.length === 1 ? list[0]!.name : list.length > 1 ? `${list.length} files` : tool.value.name;
  }
});
/** Compressing shows what is large, and what rebuilding pages would lose before somebody can agree to it. */
const weighing = computed(() => tool.value.id === 'compress-pdf' && usable.value.length > 0);
const rebuilding = computed(() => weighing.value && values.value.preset === 'reconstruct');
const seen = ref(true);
const changedPage = ref(0);
const comparedIndex = ref(0);
const comparedPair = computed(() => {
  if (!weighing.value || stale.value || !outputs.value.length) return null;
  const after = outputs.value[Math.min(comparedIndex.value, outputs.value.length - 1)];
  const items = job.value && jobs.get(job.value)?.items;
  if (!items || !after || !/\.pdf$/i.test(after.name)) return null;
  const index = sourceOfOutput(items, after.handle);
  const before = usable.value[index];
  return before ? { before, after, index } : null;
});
const missed = computed(() => {
  const s = weighing.value && usable.value.length === 1 && job.value ? jobs.get(job.value) : undefined;
  const error = s && ended(s.state) ? s.items[0]?.error : undefined;
  const info = usable.value[0]?.info;
  return error ? ways(error, values.value, info?.type === 'pdf' ? info.pages.length : 1) : [];
});
function take(w: Way) {
  if (w.id === 'split') return openTool('split', usable.value);
  values.value = { ...values.value, ...w.values };
  if (w.values?.dpi) advanced.value = true;
  again();
  if (w.run) void run();
}
const wrong = computed(() => problems(tool.value.fields, values.value));
/** The request as it stands, for showing what it would do. */
const asked = computed(() => {
  if (!media.value || Object.keys(wrong.value).length) return null;
  const step = tool.value.build(values.value, usable.value).steps[0];
  return step?.op === 'media' ? { step, extras: second.value && extra.value ? [extra.value] : [] } : null;
});
const task = computed(() => (asked.value?.step.op === 'media' ? asked.value.step.settings.task : undefined));
/** A sample shows a change of the picture or sound; a copy looks like the original. */
const sampled = computed(() =>
  asked.value && !task.value && !need.value && values.value.preset !== 'original' ? asked.value : null,
);
/** The further file, while the settings ask for one. */
const second = computed(() => {
  const x = tool.value.extra;
  return x && (!x.when || x.when(values.value)) ? x : undefined;
});
const need = computed(() =>
  tool.value.blank
    ? ''
    : usable.value.length < (tool.value.min ?? 1)
      ? tool.value.min
        ? `Add at least ${tool.value.min} files`
        : 'Add a file to begin'
      : second.value && !extra.value
        ? `Choose the ${second.value.label.toLowerCase()}`
        : merging.value && mergePageCount.value === 0
          ? 'Keep at least one page to merge'
          : rebuilding.value && !seen.value
            ? 'Looking at what would be lost…'
            : '',
);
/** Requests typed in words show what they were taken to mean. */
const steps = computed(() =>
  tool.value.id === 'command' ? tool.value.build(values.value, usable.value).steps.map(describe) : [],
);
/** What splitting the first file would do, while the settings make sense. */
const splitting = computed(() => {
  if (!splitChoice.value || !usable.value.length || Object.keys(wrong.value).length) return null;
  if (tool.value.id === 'extract') return { by: 'ranges' as const, ranges: [String(values.value.pages)] };
  const step = tool.value.build(values.value, usable.value).steps[0];
  return step?.op === 'split' ? step.rule : null;
});
/** Empty pages the person looked at and wants to keep; they belong to one file only. */
const kept = computed({
  get: () =>
    String(values.value.keep ?? '')
      .split(',')
      .filter(Boolean)
      .map(Number),
  set: (v: number[]) => {
    values.value.keep = v.join(',');
  },
});
async function pickExtra() {
  try {
    const f = (await call('pickFiles', { many: false, kinds: second.value!.kinds }))[0];
    if (f) extra.value = f;
  } catch (e) {
    report(e);
  }
}
/** What was found inside spreadsheets and presentations, so that choices can be made by name. */
const inside = computed(() =>
  usable.value.flatMap((f) => {
    const p = f.info?.type === 'document' ? f.info.parts : undefined;
    if (!p) return [];
    const t = [
      p.sheets.length ? `Sheets: ${p.sheets.map(([n, hidden]) => (hidden ? `${n} (hidden)` : n)).join(', ')}.` : '',
      p.hiddenSlides ? `${plural(p.hiddenSlides, 'slide is', 'slides are')} hidden.` : '',
      p.notes ? `${plural(p.notes, 'slide has', 'slides have')} notes.` : '',
      p.missingFonts.length ? `Fonts that aren’t on this computer: ${p.missingFonts.join(', ')}.` : '',
    ]
      .filter(Boolean)
      .join(' ');
    return t ? [{ name: f.name, text: t }] : [];
  }),
);
const outputs = computed(() => {
  const s = job.value ? jobs.get(job.value) : undefined;
  return s && ended(s.state) ? s.items.flatMap((i) => i.outputs) : [];
});
const caution = computed(() => {
  const c = tool.value.caution;
  return typeof c === 'function' ? c(values.value) : c;
});
async function follow(key: string) {
  const more = await tool.value.follow?.(key, values.value);
  if (more) values.value = { ...values.value, ...more };
}
const visible = computed(() => tool.value.fields.filter((f) => !f.when || f.when(values.value)));
const standard = computed(() => {
  if (!converting.value) return visible.value;
  const details = current.value?.info?.type === 'media' && current.value.info.details;
  return visible.value.filter((f) => {
    if (f.key === 'silences') return !!wrong.value.silences || !details || !details.duration || !details.audioTracks;
    if (['start', 'duration'].includes(f.key) && details && details.duration > 0.001 && !wrong.value[f.key]) return false;
    return !audioControlKeys.has(f.key) && f.key !== 'speed' && !(video.value && videoControlKeys.has(f.key));
  });
});
function separate(times: string) {
  if (!current.value) return;
  openTool(video.value ? 'split-video' : 'split-audio', [current.value], {
    by: 'times',
    times,
    ...(video.value ? { preset: 'high' } : {}),
  });
}
let pendingFocus = requested;
function showControl(key: string) {
  const field = tool.value.fields.find((f) => f.key === key);
  if (!field) return;
  focusMode.value = false;
  if (field.advanced && standard.value.includes(field)) advanced.value = true;
  if (values.value.preset === 'original' && !visible.value.includes(field)) key = 'preset';
  void nextTick(() => {
    if (activeId.value !== props.id) return;
    const owner = root.value?.querySelector<HTMLElement>(`[data-media-field="${key}"]`);
    if (!owner) return;
    const group = owner.closest('details');
    if (group) group.open = true;
    const selector = 'button:enabled,input:enabled,select:enabled,textarea:enabled';
    (owner.matches(selector) ? owner : owner.querySelector<HTMLElement>(selector))?.focus();
    pendingFocus = '';
  });
}
function focusEntry() {
  if (media.value && pendingFocus) showControl(pendingFocus);
}
onMounted(focusEntry);
const missing = computed(() =>
  tool.value.id === 'remove-background' && values.value.by !== 'wall' && capabilities.value && !capabilities.value.background
    ? 'The background model isn’t installed.'
    : tool.value.id === 'restore' &&
        capabilities.value &&
        !capabilities.value.components.includes(values.value.gentle ? 'restore-gentle' : 'restore')
      ? 'This needs a picture model that isn’t installed.'
      : '',
);
function addModels() {
  settingsAt.value = 'Extras';
  show('settings');
}
const signHandle = ref('');
const signConfirmed = ref(false);
const signAccepted = ref<number | null>(null);
const signNote = ref('');
const signVersion = computed(() => {
  if (!signHandle.value) return null;
  const open = tabs.find((t) => t.kind === 'document' && t.session.session === signHandle.value);
  return open?.kind === 'document' ? open.session.version : null;
});
const signClosed = computed(
  () => !!signHandle.value && !tabs.some((t) => t.kind === 'document' && t.session.session === signHandle.value),
);
watch(
  usable,
  (list) => {
    const handle = list[0]?.handle ?? '';
    const live = tabs.some((t) => t.kind === 'document' && t.session.session === handle);
    signHandle.value = live ? handle : '';
    signConfirmed.value = false;
    signAccepted.value = null;
    signNote.value = '';
  },
  { immediate: true },
);
watch(signVersion, (now, was) => {
  if (was === undefined || now === was || signClosed.value || signAccepted.value === null || now === signAccepted.value) return;
  signConfirmed.value = false;
  signAccepted.value = null;
  signNote.value = 'The document changed. Check it again, then confirm the signature.';
});
watch(signClosed, (gone) => {
  if (!gone) return;
  signConfirmed.value = false;
  signAccepted.value = null;
  signNote.value = 'The document was closed. Open it again before signing. Nothing was signed.';
});
function setSignConfirmed(on: boolean) {
  if (signClosed.value) return;
  signConfirmed.value = on;
  signAccepted.value = on ? signVersion.value : null;
  if (on) signNote.value = '';
}
let followRun = false;
function userMoved(e: Event) {
  if (!(e.target instanceof Element && e.target.closest('.result'))) followRun = false;
}
watch(
  () => job.value && jobs.get(job.value)?.state,
  async (state) => {
    if (!state || !ended(state)) return;
    document.removeEventListener('focusin', userMoved);
    if (!followRun) return;
    await nextTick();
    if (followRun && activeId.value === props.id && !document.querySelector('[aria-modal=true]'))
      root.value?.querySelector<HTMLElement>('.result')?.focus();
    followRun = false;
  },
);
async function run() {
  if (starting.value || job.value || editedImage(usable.value)) return;
  for (const f of usable.value) {
    const issue = sourceProblem(f);
    if (!issue) continue;
    if (tool.value.id === 'sign') {
      setSignConfirmed(false);
      signNote.value = issue;
    }
    notify('Review the document again', issue, 'error');
    return;
  }
  tried.value = true;
  if (tool.value.id === 'sign') {
    const reason = signAllowed({
      confirmed: signConfirmed.value,
      accepted: signAccepted.value,
      current: signVersion.value,
      closed: signClosed.value,
    });
    if (reason) {
      signNote.value = reason;
      return;
    }
  }
  const error = Object.keys(wrong.value)[0];
  if (media.value && error) showControl(error);
  if (need.value || error || (splitting.value && !splitReady.value)) return;
  focusMode.value = false;
  starting.value = true;
  leftOut.value = [...omitted.value];
  followRun = !!root.value?.contains(document.activeElement);
  document.addEventListener('focusin', userMoved);
  try {
    const rawPlan = tool.value.build(
        values.value,
        second.value && extra.value ? [...usable.value, extra.value] : usable.value,
        beside.value,
      ),
      p = merging.value ? buildMergePlan(rawPlan, usable.value, mergeSelections.value) : rawPlan,
      // Files that are worked on one by one all get the extra file as their second.
      own = second.value ? extra.value : null,
      shared = own && !p.combine ? [own] : [],
      inputs = own && p.combine ? [...usable.value, own] : usable.value;
    const id = await call('start', {
      request: {
        schema: 1,
        inputs: inputs.map((f) => ({ handle: f.handle, revision: f.revision })),
        extras: [...shared, ...beside.value].map((f) => ({ handle: f.handle, revision: f.revision })),
        steps: p.steps,
        pattern: p.pattern,
        combine: p.combine,
        resource: settings.resource,
      },
    });
    await track(id);
    void rememberLanguages(values.value);
    if (media.value) void rememberClips(values.value).catch(report);
    job.value = id;
    // Secrets stay only as long as they are needed.
    for (const f of tool.value.fields) if (f.type === 'password' && tool.value.extra) values.value[f.key] = '';
    void finished(id).catch(report);
  } catch (e) {
    document.removeEventListener('focusin', userMoved);
    report(e);
  } finally {
    starting.value = false;
  }
}
function again() {
  document.removeEventListener('focusin', userMoved);
  if (job.value) void dropJob(job.value);
  job.value = '';
  stale.value = false;
  left.value = false;
}
/** A closer look at finished files, once somebody asks for it. */
const left = ref(false);
const results = ref<{ handle: string; name: string }[]>([]);
watch([left, outputs], async ([show, list], [, old]) => {
  if (list !== old) results.value = [];
  if (!show || !list.length || results.value.length) return;
  try {
    results.value = await Promise.all(
      list.slice(0, 50).map(async (o) => ({ handle: (await call('useOutput', { handle: o.handle })).handle, name: o.name })),
    );
  } catch (e) {
    report(e);
  }
});
/** The list changed after this result was made. */
const stale = ref(false);
const drafts = computed(() => outputs.value.some((o) => !o.saved));
const mediaState = () => JSON.stringify(tool.value.fields.map((field) => values.value[field.key]));
const initialState = converting.value ? mediaState() : '';
const keptState = ref('');
function markKept() {
  keptState.value = mediaState();
}
function mediaDirty() {
  if (!converting.value || !usable.value.length) return false;
  const data = mediaState();
  return data !== initialState && data !== keptState.value;
}
watch(
  () => converting.value && !stale.value && outputs.value.length > 0 && !drafts.value,
  (saved) => {
    if (saved) markKept();
  },
);
const busy = () => starting.value || underWay(job.value) || saving.value;
const issue = computed(() => usable.value.map(sourceProblem).find(Boolean));
const signedMerge = computed(() => merging.value && usable.value.some((f) => f.info?.type === 'pdf' && f.info.signed));
if (props.dock) {
  const dock = props.dock;
  const dirty = () => drafts.value || (changed.value && !outputs.value.length);
  dock.dirty = dirty;
  dock.busy = busy;
  dock.guard = (leave) => {
    if (busy()) notify('This task is still running', 'Wait for it to finish or cancel it first.');
    else if (dirty()) pendingLeave.value = leave;
    else leave();
  };
  watch(
    [files, values, mergeSelections, extra, beside],
    () => {
      changed.value = true;
    },
    { deep: 2 },
  );
} else {
  unsaved.set(props.id, () => drafts.value || mediaDirty());
  running.set(props.id, busy);
}
watch([files, mergeSelections], () => {
  // A finished result that nobody saved is worth more than an up-to-date form.
  if (drafts.value) stale.value = true;
  else if (job.value) again();
});
onUnmounted(() => {
  document.removeEventListener('focusin', userMoved);
  if (job.value) void dropJob(job.value);
});
</script>
<template>
  <div
    ref="root"
    class="tool split"
    @pointerdown.capture="startGesture"
    @pointerup.capture="endGesture"
    @pointercancel.capture="endGesture"
    @keydown.capture="gesture = 0"
    :class="{ docked: dock, studio: media, focused: media && focusMode }"
    :data-studio="media ? (tool.group === 'Video Tools' ? 'video' : 'audio') : undefined"
  >
    <MediaHeader
      v-if="media"
      :tab="id"
      :gesture="gesture"
      v-model="values"
      v-model:library="library"
      v-model:focus="focusMode"
      :tool="tool"
      :current="current"
      :files="usable"
      :locked="!!job || starting"
      @add="fileList?.pick()"
      @control="showControl"
    >
      <template #actions>
        <StudioProject
          v-if="converting && current && files.length === 1 && !second"
          :studio="video ? 'video' : 'audio'"
          :file="current"
          :disabled="!!job || starting"
          :pack="() => mediaProject(tool.fields, values)"
          :restore="openMediaProject"
          @kept="markKept"
        />
        <SendTo v-if="current" :key="current.handle" :file="current" />
        <button v-if="!job" type="submit" class="btn primary" :form="mediaForm" :disabled="starting || !!issue || !!need">
          <AppIcon name="export" :size="17" />{{ typeof tool.button === 'string' ? tool.button : tool.button(values) }}
        </button>
      </template>
    </MediaHeader>
    <div
      class="work"
      :class="{
        'scroll with-media': (media && current) || weighing || expandedMergeFiles.length > 0,
        tall: weighing,
        loaded: media && current,
      }"
    >
      <header v-if="!media">
        <h1>{{ splitChoice ? 'Split PDF' : tool.name }}</h1>
        <p class="muted">{{ tool.summary }}</p>
      </header>
      <div v-if="!job && splitChoice" class="switch" role="group" aria-label="Split into">
        <button type="button" class="btn" :aria-pressed="tool.id === 'extract'" @click="switchSplit('extract')">One PDF</button>
        <button type="button" class="btn" :aria-pressed="tool.id === 'split'" @click="switchSplit('split')">
          Separate files
        </button>
      </div>
      <div v-if="!job && tool.id === 'compress-pdf'" class="switch" role="group" aria-label="Compression goal">
        <button type="button" class="btn" :aria-pressed="values.preset !== 'target'" @click="compression(false)">
          Smaller file
        </button>
        <button type="button" class="btn" :aria-pressed="values.preset === 'target'" @click="compression(true)">
          Size limit
        </button>
      </div>
      <FileList
        v-if="!tool.blank && !(dock && job)"
        v-show="!media || !current || (library && !focusMode)"
        ref="fileList"
        v-model="files"
        @picked="afterPick"
        :kinds="tool.kinds"
        :many="tool.many"
        :ordered="tool.ordered"
      >
        <template #row="{ file }">
          <button
            v-if="media && file.handle && !file.error"
            type="button"
            class="icon-btn preview-item"
            :aria-label="'Preview ' + file.name"
            :aria-pressed="current?.handle === file.handle"
            @click="index = usable.indexOf(file)"
          >
            <AppIcon :name="current?.handle === file.handle ? 'check' : 'play'" :size="16" />
          </button>
          <button
            v-if="merging && !job && isExpandablePdf(file)"
            :disabled="starting"
            type="button"
            class="btn quiet merge-pages-btn"
            :class="{ custom: mergeFileSummary(file).custom }"
            :aria-expanded="expandedMerge.includes(file.handle)"
            :aria-label="`Choose pages in ${file.name}`"
            @click="toggleMergePages(file.handle)"
          >
            <span>{{ mergeFileSummary(file).buttonLabel }}</span>
            <AppIcon :name="expandedMerge.includes(file.handle) ? 'chevron-down' : 'chevron'" :size="15" />
          </button>
        </template>
      </FileList>
      <div v-else-if="tool.blank && !outputs.length" class="sheetart" aria-hidden="true">
        <i :class="{ grid: values.grid === true, wide: values.landscape === 'landscape' }" />
      </div>
      <template v-if="!job">
        <MergePages
          v-for="file in expandedMergeFiles"
          :key="file.handle"
          v-model:selections="mergeSelections"
          :file="file"
          @collapse="collapseMergePages(file.handle)"
        />
      </template>
      <p v-if="issue && !media" class="note warn" role="alert">{{ issue }}</p>
      <template v-if="merging && usable.length && !job">
        <p class="hint">{{ stem(usable[0]!.name) }}-merged.pdf · {{ plural(mergePageCount, 'page') }}</p>
        <p v-if="signedMerge" class="note warn">Signatures on the originals do not certify the merged copy.</p>
        <button
          v-if="usable.every((f) => f.info?.type === 'pdf')"
          type="button"
          class="link start"
          @click="openTool('interleave', usable)"
        >
          Alternate scans
        </button>
      </template>
      <SplitPreview
        v-if="splitting && !job && !issue"
        v-model:ready="splitReady"
        :one="tool.id === 'extract'"
        :draft="session?.session === usable[0]?.handle ? session : undefined"
        @select="selectPage"
        v-model="kept"
        :file="usable[0]!"
        :rule="splitting"
        :single="usable.length === 1"
      />
      <SizeReport
        v-if="weighing && !outputs.length && !issue"
        v-model:ready="seen"
        :files="usable"
        :ask="sizeAsk(values)"
        :rebuild="rebuilding"
        title="What makes it large"
        @report="changedPage = largestChangePage($event)"
      />
      <ResultPreview v-if="media && taken && !/\.(srt|vtt)$/.test(outputs[0]?.name ?? '')" :key="job" :outputs="outputs" />
      <div v-else-if="media && current" class="stage scroll">
        <label v-if="usable.length > 1" class="row"
          >Preview
          <select class="select grow" v-model="index">
            <option v-for="(item, i) in usable" :key="item.handle" :value="i">{{ item.name }}</option>
          </select>
        </label>
        <ClipPreview
          v-model="values"
          :key="current.handle"
          :file="current"
          :output="taken ? undefined : clipResult"
          :video="tool.group === 'Video Tools'"
          :locked="!!job || starting"
          :batch="usable.length > 1"
          :range="has('start')"
          :cuts="has('cuts')"
          :request="sampled"
          @separate="separate"
          @vue:mounted="focusEntry"
        />
      </div>
      <template v-else-if="comparedPair">
        <label v-if="outputs.length > 1" class="row">
          Compare file
          <select v-model="comparedIndex" class="select grow">
            <option v-for="(item, i) in outputs" :key="item.handle" :value="i">{{ item.name }}</option>
          </select>
        </label>
        <PdfBeforeAfter
          :key="`${job}-${comparedPair.after.handle}`"
          :before="comparedPair.before"
          :after="comparedPair.after"
          :initial-page="comparedPair.index === 0 ? changedPage : 0"
        />
      </template>
      <ResultPreview v-else-if="outputs.length" :key="job" :outputs="outputs" />
      <SizeReport v-if="weighing && left && results.length" :files="results" :ask="sizeAsk(values)" title="What is still large" />
    </div>
    <aside v-show="!media || !focusMode" class="inspector scroll" aria-label="Settings">
      <p v-if="media && issue" class="note warn" role="alert">{{ issue }}</p>
      <p v-if="stale" class="hint" role="status">
        The file list has changed since this result was made. Save it, or choose Change settings to run again.
      </p>
      <details v-if="excluded.length" class="note warn">
        <summary>{{ excluded.length }} left out</summary>
        <ul>
          <li v-for="(file, i) in excluded" :key="i">
            {{ file.name }} ·
            {{
              file.error?.code === 'passwordRequired' || file.error?.code === 'wrongPassword'
                ? 'Enter the password in the file list'
                : 'Could not open this file'
            }}
            <button
              type="button"
              class="link"
              v-if="file.handle && file.error?.code === 'damaged' && /\.pdf$/i.test(file.name)"
              @click="openTool('repair-pdf', [{ ...file, error: null }])"
            >
              Repair PDF
            </button>
          </li>
        </ul>
      </details>
      <p v-if="weighing && usable.length === 1" class="hint num">
        Original · {{ exact(usable[0]!.bytes) }}<br />
        <template v-if="values.limit">Limit · {{ exact(Number(values.limit)) }}<br /></template>
        <template v-if="outputs.length">Result · {{ exact(outputs[0]!.facts.bytes) }}</template>
      </p>
      <ResultPanel
        v-model:saving="saving"
        :source="tool.id"
        v-if="job"
        :key="job"
        :excluded="excluded.length"
        :job="job"
        @again="again"
      >
        <template v-if="nextPdf" #review
          ><button type="button" class="btn" @click="compress(nextPdf.handle)">Compress PDF</button></template
        ><template v-else-if="weighing" #review
          ><button type="button" class="link start" :aria-expanded="left" @click="left = !left">
            {{ left ? 'Hide what is still large' : 'See what is still large' }}
          </button></template
        >
      </ResultPanel>
      <div v-if="missed.length" class="stack ways">
        <h2>What you can do</h2>
        <div v-for="w in missed" :key="w.id" class="field">
          <button type="button" class="btn wide" @click="take(w)">{{ w.label }}</button><span class="hint">{{ w.hint }}</span>
        </div>
      </div>
      <form v-if="!job" :id="media ? mediaForm : undefined" class="stack form" @submit.prevent="run">
        <template v-if="media">
          <header v-if="!converting || !current">
            <h2>{{ current ? tool.name : tool.group === 'Video Tools' ? 'Video Studio' : 'Audio Studio' }}</h2>
            <p class="hint">{{ tool.summary }}</p>
          </header>
          <div v-if="conflicts.length" class="note warn stack" role="alert">
            <span>{{ copyProblem }}</span>
            <span class="hint">{{ conflicts.map((f) => f.label).join(' · ') }}</span>
            <button type="button" class="btn" @click="values.preset = previousQuality">Keep edits and convert</button>
            <button type="button" class="link" @click="clearEdits">Clear edits and copy streams</button>
          </div>
          <p v-else-if="video && values.preset === 'original'" class="hint">
            Choose another quality to trim, reframe or adjust the sound.
          </p>
          <VideoControls
            v-if="video"
            :all="tool.fields"
            v-model="values"
            :fields="visible"
            :wrong="wrong"
            @vue:mounted="focusEntry"
          />
          <AudioControls
            v-if="converting"
            v-model="values"
            :fields="visible"
            :wrong="wrong"
            :video="video"
            @vue:mounted="focusEntry"
          />
          <h2 v-if="converting">Export copy</h2>
        </template>
        <div v-if="second" class="field">
          <span class="label">{{ second.label }}</span><button type="button" class="btn wide" @click="pickExtra">
            <AppIcon name="open" :size="18" /><span class="clip">{{ extra?.name ?? 'Choose…' }}</span></button
          ><span class="hint">{{ second.hint }}</span>
        </div>
        <BesideFiles v-if="tool.beside" v-model="beside" :about="tool.beside" />
        <p v-for="x in inside" :key="x.name" class="hint">
          <template v-if="usable.length > 1">{{ x.name }}. </template>{{ x.text }}
        </p>
        <template v-for="f in standard" :key="f.key"
          ><ToolField
            v-if="!f.advanced || advanced"
            :data-media-field="media ? f.key : undefined"
            v-model="values[f.key]!"
            :field="f"
            :problem="tried ? wrong[f.key] : undefined"
            @update:model-value="follow(f.key)"
        /></template>
        <SavedSettings v-if="tool.kept" v-model="values" :tool="tool" :blocked="Object.keys(wrong).length > 0" />
        <button
          v-if="(media ? standard : tool.fields).some((f) => f.advanced)"
          type="button"
          class="link start"
          :aria-expanded="advanced"
          @click="advanced = !advanced"
        >
          {{ advanced ? 'Fewer options' : 'More options' }}
        </button>
        <template v-if="steps.length"
          ><h2>Steps</h2>
          <ol class="steps">
            <li v-for="(s, i) in steps" :key="i">{{ s }}</li>
          </ol></template
        >
        <p v-else-if="!tool.fields.length" class="muted">No settings are needed. You can check the result before saving it.</p>
        <TrackPlan
          v-if="media && current && asked && !['stills', 'sheet', 'captions'].includes(String(task))"
          :file="current"
          :step="asked?.step ?? null"
        />
        <label v-if="tool.id === 'sign'" class="field">
          <span class="label">Confirmation</span>
          <span class="row"
            ><input
              type="checkbox"
              :checked="signConfirmed"
              :disabled="signClosed"
              @change="setSignConfirmed(($event.target as HTMLInputElement).checked)"
            />
            I have checked this version and want to sign it</span
          >
        </label>
        <p v-if="tool.id === 'sign' && signNote" class="note warn" role="status">{{ signNote }}</p>
        <div v-if="caution" class="note"><AppIcon name="info" :size="18" />{{ caution }}</div>
        <div v-if="mergeCustom && !job" class="row merge-summary">
          <span class="hint grow num">Merged PDF: {{ plural(mergePageCount, 'page') }}</span>
          <button type="button" class="link" @click="resetMergePages">Reset page choices</button>
        </div>
        <div v-if="missing" class="note warn"><AppIcon name="warning" :size="18" />{{ missing }}</div>
        <button v-if="missing" type="button" class="link start" @click="addModels">Add models from this computer</button>
        <button
          v-if="!media"
          type="submit"
          class="btn primary big wide"
          :disabled="
            starting || !!issue || (splitting && !splitReady) || !!need || (tool.id === 'sign' && (!signConfirmed || signClosed))
          "
        >
          {{ typeof tool.button === 'string' ? tool.button : tool.button(values) }}
        </button>
        <button
          v-if="tool.id === 'ocr' && usable.length === 1"
          type="button"
          class="link"
          @click="openTool('review-ocr', usable)"
        >
          Check the words first
        </button>
        <button
          v-if="['pdf-to-excel', 'pdf-to-csv'].includes(tool.id) && usable.length === 1"
          type="button"
          class="link"
          @click="openTool('tables', usable)"
        >
          Choose tables and columns first · Review in Spreadsheet Studio
        </button>
        <p class="hint centre">{{ need || 'Runs on this computer. Your originals stay unchanged.' }}</p>
      </form>
    </aside>
    <ModalDialog v-if="pendingLeave" title="Leave this task?" @close="pendingLeave = null">
      <p>
        {{ drafts ? 'The result has not been saved.' : 'The settings and file choices for this task will be lost.' }} Your PDF
        stays open.
      </p>
      <div class="actions">
        <button type="button" class="btn" autofocus @click="pendingLeave = null">Keep working</button>
        <button type="button" class="btn danger" @click="pendingLeave()">Discard and continue</button>
      </div>
    </ModalDialog>
  </div>
</template>
<style scoped>
.studio .note.stack {
  display: grid;
}
.tool.studio {
  grid-template-rows: auto minmax(0, 1fr);
  min-width: 0;
}
.studio > :deep(.studio-head) {
  grid-column: 1 / -1;
}
.tool.studio.focused {
  grid-template-columns: minmax(0, 1fr);
}
.studio .inspector {
  padding: 14px 16px 24px;
  min-width: 0;
}
.studio .form {
  gap: 14px;
}
.studio .work {
  min-width: 0;
  padding: 16px;
}
.studio .work.loaded {
  flex-direction: row;
  padding: 0;
  gap: 0;
  background: var(--stage);
}
.loaded :deep(.files) {
  flex: 0 0 clamp(230px, 21vw, 305px);
  min-width: 0;
  min-height: 0;
  max-height: none;
  border-radius: 0;
  border: 0;
  border-right: 1px solid var(--line);
  padding: 12px;
}
.loaded :deep(.files header),
.loaded :deep(.files li) {
  flex-wrap: wrap;
  gap: 4px;
}
.loaded :deep(.files .grow) {
  min-width: 90px;
}
.loaded :deep(.files li:has(.preview-item[aria-pressed='true'])) {
  background: var(--light);
  color: var(--accent);
}
.stage {
  flex: 1;
  min-width: 0;
  padding: 12px;
}
.stage > .row {
  margin-bottom: 10px;
}
.stage > .row .select {
  min-width: 0;
}
@media (max-width: 1180px) {
  .studio .work.loaded {
    flex-direction: column;
  }
  .loaded :deep(.files) {
    flex: none;
    max-height: 35%;
    padding: 8px;
    overflow-y: auto;
  }
}
@media (max-width: 760px) {
  .stage {
    overflow: visible;
  }
  .loaded :deep(.files) {
    max-height: 240px;
  }
}

.switch {
  display: flex;
  gap: 4px;
}
.switch .btn {
  flex: 1;
  white-space: normal;
}
.switch .btn[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.tool.docked {
  display: block;
  height: auto;
  background: var(--panel);
  overflow-wrap: anywhere;
}
.docked .work,
.docked .inspector {
  padding: 16px;
  gap: 12px;
  overflow: visible;
  border: 0;
}
.docked .work {
  padding-bottom: 0;
}
.docked .work h1 {
  font-size: 19px;
  padding-right: 34px;
}
.docked .form {
  gap: 12px;
}
.docked :deep(.files) {
  flex: none;
  min-height: 0;
}
.docked :deep(.files .list) {
  max-height: 230px;
}
.docked :deep(.files li),
.docked :deep(.row) {
  flex-wrap: wrap;
}
.docked :deep(.files li .grow) {
  min-width: 90px;
}
.docked :deep(.fit) {
  flex: none;
  white-space: nowrap;
}
.docked :deep(.result) {
  min-width: 0;
}

.tool {
  height: 100%;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 320px;
}
.work {
  display: flex;
  flex-direction: column;
  gap: 20px;
  min-height: 0;
  padding: 28px 32px 32px;
}
.with-media :deep(.files) {
  min-height: 154px;
  max-height: 240px;
  flex-shrink: 0;
}
.tall > :deep(*) {
  flex-shrink: 0;
}
.tall :deep(.files) {
  min-height: 0;
}
header {
  display: grid;
  gap: 4px;
}
.steps {
  display: grid;
  gap: 6px;
  padding-left: 20px;
  list-style: decimal;
}
.inspector {
  padding: 28px 20px;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.form {
  gap: 18px;
}
.start {
  justify-self: start;
}
.centre {
  text-align: center;
}
.tool:has(.merge-pages-btn) :deep(.files li) {
  flex-wrap: wrap;
  gap: 6px;
}
.tool:has(.merge-pages-btn) :deep(.files li .grow) {
  min-width: 90px;
}
.tool:has(.merge-pages-btn) :deep(.files .facts) {
  flex-wrap: wrap;
}
.merge-pages-btn {
  min-height: 28px;
  padding: 0 9px;
  font-size: 12.5px;
  color: var(--muted);
  flex-shrink: 0;
}
.merge-pages-btn.custom {
  background: var(--tint);
  color: var(--tint-ink);
  border-color: var(--line);
}
:global([data-theme='contrast']) .merge-pages-btn.custom {
  border-color: var(--line-strong);
  font-weight: 600;
}
.merge-summary {
  flex-wrap: wrap;
}
.sheetart {
  flex: 1;
  display: grid;
  place-items: center;
  min-height: 0;
  border-radius: var(--r-l);
  background: var(--stage);
}
.sheetart i {
  height: 72%;
  aspect-ratio: 1 / 1.414;
  background: #fff;
  box-shadow: var(--shadow-2);
  transition: aspect-ratio var(--slow);
}
.sheetart i.wide {
  height: 52%;
  aspect-ratio: 1.414;
}
.sheetart i.grid {
  background-image: linear-gradient(#d5ddd9 1px, transparent 1px), linear-gradient(90deg, #d5ddd9 1px, transparent 1px);
  background-size: 14px 14px;
}
@media (max-width: 1100px) {
  .tool {
    grid-template-columns: minmax(0, 1fr) 288px;
  }
  .work {
    padding: 20px;
    gap: 16px;
  }
  .inspector {
    padding: 20px 16px;
  }
}
</style>
