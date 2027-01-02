<script setup lang="ts">
import StudioHeader from '@/components/work/StudioHeader.vue';
import StatusBar from '@/components/work/StatusBar.vue';
import { oneOnly, remembered } from '@/components/work/panels';
import PdfHeader from '@/editor/PdfHeader.vue';
import SendTo from '@/components/work/SendTo.vue';
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  onUnmounted,
  provide,
  reactive,
  ref,
  useId,
  useTemplateRef,
  watch,
} from 'vue';
import type { Area } from '@/bindings/Area';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import TileSurface from '@/components/TileSurface.vue';
import AddToNote from '@/notes/links/AddToNote.vue';
import { backToNote, usePlace } from '@/notes/jump';
import PrivateNotes from '@/documents/privateNotes/PrivateNotes.vue';
import BookmarkPanel from '@/editor/BookmarkPanel.vue';
import LinkedCompare from '@/editor/LinkedCompare.vue';
import MagnifierLens from '@/editor/MagnifierLens.vue';
import PageView from '@/editor/PageView.vue';
import ReflowView from '@/editor/ReflowView.vue';
import PagesGrid from '@/editor/PagesGrid.vue';
import PdfInspector from '@/editor/PdfInspector.vue';
import PresentView from '@/editor/PresentView.vue';
import PrintDialog from '@/editor/PrintDialog.vue';
import ReaderPanel from '@/editor/ReaderPanel.vue';
import { createLastPlaceTracker } from '@/editor/lastPlace';
import { draw } from '@/lib/bridge';
import { editors } from '@/lib/carry';
import { copyText } from '@/lib/clipboard';
import {
  createEditor,
  duplicate,
  editorKey,
  groupSearchHits,
  openPdfTool,
  pdfScope,
  textInArea,
  toDisplayPoint,
  trailPush,
  trailStep,
  type Trail,
} from '@/lib/editor';
import { plural } from '@/lib/format';
import { hint, typing, useShortcuts, useVisible } from '@/lib/shortcuts';
import { handovers, modeSetters, notify, openFiles, settings, unsaved, type Tab } from '@/lib/store';
import { paint } from '@/lib/tiles';
import type { Mode } from '@/lib/tools';
const emit = defineEmits<{ savePreview: []; closeTask: [] }>();
const props = defineProps<{ preview?: boolean; task?: boolean; tab: Extract<Tab, { kind: 'document' }> }>();
const openedMode = (mode: string): Mode =>
  mode === 'view' ||
  mode === 'edit' ||
  mode === 'add' ||
  mode === 'annotate' ||
  mode === 'form' ||
  mode === 'redact' ||
  mode === 'pages'
    ? mode
    : 'view';
const ed = createEditor(props.tab, openedMode(props.tab.mode));
provide(editorKey, ed);
const privateNotes = useTemplateRef<InstanceType<typeof PrivateNotes>>('privateNotes');
const privateOpen = ref(false);
const prefix = useId();
watch(
  () => props.tab.visualSignature,
  (requested) => {
    if (!requested) return;
    delete props.tab.visualSignature;
    if (ed.mode.value === 'add') ed.addTool.value = 'signature';
  },
  { immediate: true },
);
if (props.preview) modeSetters.delete(props.tab.id);
else {
  editors.set(props.tab.id, ed);
  unsaved.set(props.tab.id, () => ed.pending.value);
}
const visible = useVisible(),
  windowVisible = ref(!document.hidden),
  active = computed(() => visible.value && windowVisible.value),
  root = useTemplateRef<HTMLElement>('root'),
  rail = useTemplateRef<HTMLElement>('rail');
const GAP = 18,
  PX = 96 / 72,
  zoom = ref(PX),
  fitted = ref<'width' | 'page' | null>('width'),
  view = reactive({ top: 0, h: 800, w: 900 });
const pages = computed(() => ed.info.value.pages),
  viewPages = computed(() => pages.value.map((p, i) => ({ ...p, ...ed.viewSize(i) }))),
  facing = ref(false),
  presenting = ref(false);
/** Pages side by side: one, or a facing pair with the cover on its own. */
const rows = computed(() => {
  const n = pages.value.length;
  if (!facing.value) return pages.value.map((_, i) => [i]);
  const out = n ? [[0]] : [];
  for (let i = 1; i < n; i += 2) out.push(i + 1 < n ? [i, i + 1] : [i]);
  return out;
});
const widest = computed(() =>
  Math.max(1, ...rows.value.map((r) => r.reduce((w, i) => w + viewPages.value[i]!.width, 0) + (r.length - 1) * 6)),
);
/** Place of every page, so only the pages near the window need to exist. */
const places = computed(() => {
  let y = GAP;
  return rows.value.flatMap((r) => {
    const top = y;
    y += Math.max(...r.map((i) => viewPages.value[i]!.height)) * zoom.value + GAP;
    const [a, b] = r.map((i) => viewPages.value[i]!.width);
    return b === undefined
      ? [{ top, shift: 0 }]
      : [
          { top, shift: -(a! / 2 + 3) * zoom.value },
          { top, shift: (b / 2 + 3) * zoom.value },
        ];
  });
});
const tops = computed(() => places.value.map((p) => p.top));
const total = computed(
  () => (tops.value.at(-1) ?? 0) + Math.max(0, ...viewPages.value.slice(-2).map((p) => p.height)) * zoom.value + GAP + 40,
);
/** The left page of a row. */
const head = (i: number) => (i > 0 && tops.value[i] === tops.value[i - 1] ? i - 1 : i);
/** The first page of the row before or after. */
function row(by: 1 | -1) {
  // A repeated key can arrive before the browser reports the previous scroll.
  scrolled();
  let i = head(ed.current.value) + by;
  while (by > 0 && i < pages.value.length && head(i) !== i) i++;
  return Math.min(pages.value.length - 1, Math.max(0, head(Math.max(0, i))));
}
const seen = computed<number[]>((previous) => {
  const out: number[] = [],
    lo = view.top - 500,
    hi = view.top + view.h + 500;
  for (let i = head(find(lo)); i < pages.value.length && tops.value[i]! < hi; i++) out.push(i);
  // This is a contiguous range. Scrolling inside the same range needs no
  // cache eviction or page list update.
  if (previous && previous.length === out.length && previous[0] === out[0]) return previous;
  return out;
});
watch(seen, ed.keepPages, { immediate: true });
/** Last page starting at or above a position, by halving. */
function find(y: number) {
  let a = 0,
    b = tops.value.length - 1;
  while (a < b) {
    const m = (a + b + 1) >> 1;
    if (tops.value[m]! <= y) a = m;
    else b = m - 1;
  }
  return a;
}
function scrolled() {
  const r = root.value;
  if (!r) return;
  view.top = r.scrollTop;
  ed.current.value = head(find(r.scrollTop + r.clientHeight * 0.35));
}
type Visit = { page: number; y: number };
const trail = ref<Trail<Visit>>({ list: [{ page: 0, y: 0 }], at: 0 }),
  canBack = computed(() => trail.value.at > 0),
  canForward = computed(() => trail.value.at < trail.value.list.length - 1);
/** Where the person is now, as a page and a distance down it. */
function here(): Visit {
  const r = root.value,
    page = ed.current.value,
    y = r ? Math.max(0, (r.scrollTop - ((tops.value[page] ?? 0) - 12)) / zoom.value) : 0;
  return { page, y };
}
function jumpTo(i: number, y = 0): Promise<boolean> {
  const scroll = () => {
    void nextTick(() => root.value?.scrollTo({ top: (tops.value[i] ?? 0) - 12 + y * zoom.value }));
    return true;
  };
  if (ed.mode.value !== 'pages' || props.task) return Promise.resolve(scroll());
  const set = modeSetters.get(props.tab.id);
  if (!set) return Promise.resolve(false);
  return Promise.resolve(set('view')).then((ok) => (ok ? scroll() : false));
}
function goTo(i: number, y = 0) {
  if (!pages.value[i]) return;
  const now = here(),
    offset = Math.max(0, y);
  const same = now.page === i && Math.abs(now.y - offset) < 2;
  void jumpTo(i, offset).then((ok) => {
    if (!ok || same) return;
    const list = trail.value.list.slice(0, trail.value.at + 1);
    list[trail.value.at] = now;
    trail.value = trailPush({ list, at: trail.value.at }, { page: i, y: offset });
  });
}
ed.goTo = goTo;
const linked = usePlace(
  () => props.tab.file.handle,
  (place) => {
    if (!place.page) return;
    const p = place.page - 1;
    if (!pages.value[p]) return notify('This page is unavailable', 'Return to the note to check the link.');
    void nextTick(() => requestAnimationFrame(() => goTo(p)));
  },
);
ed.reveal = jumpTo;
function stepTrail(by: -1 | 1) {
  const list = trail.value.list.slice();
  list[trail.value.at] = here();
  const step = trailStep({ list, at: trail.value.at }, by);
  if (!step) return;
  trail.value = step.trail;
  jumpTo(step.item.page, step.item.y);
}
watch(
  () => pages.value.length,
  (n) => {
    const count = Math.max(0, n - 1),
      page = Math.min(ed.current.value, count);
    trail.value = { list: [{ page, y: 0 }], at: 0 };
  },
);
function setZoom(z: number) {
  const r = root.value,
    next = Math.min(8, Math.max(0.1, z));
  if (!r) return;
  const top = r.scrollTop === 0;
  const i = find(r.scrollTop + r.clientHeight / 2),
    k = (r.scrollTop + r.clientHeight / 2 - tops.value[i]!) / zoom.value;
  zoom.value = next;
  void nextTick(() => {
    r.scrollTop = top ? 0 : tops.value[i]! + k * next - r.clientHeight / 2;
  });
}
/** Fills the window with a part of a page. */
ed.zoomTo = (page: number, a: Area) => {
  const r = root.value,
    p = viewPages.value[page],
    natural = pages.value[page];
  if (!r || !p || !natural) return;
  fitted.value = null;
  zoom.value = Math.min(8, Math.max(0.1, Math.min((view.w - 24) / a.w, (view.h - 24) / a.h)));
  const middle = toDisplayPoint(a.x + a.w / 2, a.y + a.h / 2, natural.width, natural.height, ed.turnOf(page));
  void nextTick(() => {
    const wide = Math.max(view.w, widest.value * zoom.value + 40),
      left = wide / 2 + (places.value[page]?.shift ?? 0) - (p.width / 2) * zoom.value;
    r.scrollTo({
      top: tops.value[page]! + middle.y * zoom.value - view.h / 2,
      left: left + middle.x * zoom.value - view.w / 2,
    });
  });
};
/** Goes to a page by its label or its position. */
const jump = ref<string | null>(null),
  label = (i: number) => pages.value[i]?.label ?? String(i + 1),
  labelled = computed(() => pages.value.some((p, i) => p.label && p.label !== String(i + 1)));
function leap() {
  const t = jump.value?.trim().toLowerCase();
  jump.value = null;
  if (!t) return;
  const named = pages.value.findIndex((p) => p.label?.toLowerCase() === t),
    n = /^\d+$/.test(t) ? Number(t) - 1 : -1,
    to = named >= 0 ? named : n;
  if (pages.value[to]) goTo(to);
  else
    notify(
      'There is no such page',
      labelled.value ? 'Type a page label or a number.' : `Type a number from 1 to ${pages.value.length}.`,
      'error',
    );
}
function fit(how: 'width' | 'page') {
  fitted.value = how;
  const p = viewPages.value[ed.current.value];
  if (!p) return;
  const w = (view.w - 56) / widest.value;
  setZoom(
    how === 'width'
      ? Math.min(w, PX * 1.6)
      : Math.min((view.w - 56) / (facing.value ? widest.value : p.width), (view.h - 2 * GAP) / p.height),
  );
}
function manual(z: number) {
  fitted.value = null;
  setZoom(z);
}
function wheel(e: WheelEvent) {
  if (auto.value) stopAuto();
  if (!e.ctrlKey && !e.metaKey) return;
  e.preventDefault();
  manual(zoom.value * Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0025)));
}
const reader = ref(false),
  panelMounted = ref(false),
  panel = ref<{ stop: () => void; playing: () => boolean } | null>(null),
  quiet = ref(false),
  magnifier = ref(false),
  auto = ref(false),
  autoSpeed = ref(40),
  reflow = ref(false),
  reflowFrom = ref({ page: 0, y: 0 }),
  compareId = ref<string | null>(null);
let autoFrame = 0,
  lastAuto = 0;
function stopAuto() {
  auto.value = false;
  cancelAnimationFrame(autoFrame);
  autoFrame = 0;
  lastAuto = 0;
}
function autoTick(now: number) {
  if (!auto.value || !active.value) return;
  const r = root.value;
  if (!r) {
    stopAuto();
    return;
  }
  if (lastAuto) r.scrollTop += (autoSpeed.value * (now - lastAuto)) / 1000;
  lastAuto = now;
  if (r.scrollTop + r.clientHeight >= r.scrollHeight - 1) {
    stopAuto();
    return;
  }
  autoFrame = requestAnimationFrame(autoTick);
}
watch([auto, active], ([on, shown]) => {
  cancelAnimationFrame(autoFrame);
  autoFrame = 0;
  lastAuto = 0;
  if (!on || !shown) return;
  const r = root.value;
  if (!r || r.scrollHeight <= r.clientHeight + 1) {
    auto.value = false;
    notify('Nothing more to scroll', 'Everything fits in the window already.');
    return;
  }
  autoFrame = requestAnimationFrame(autoTick);
});
watch(quiet, (on) => {
  if (on) privateNotes.value?.close();
});
watch(reader, (on) => {
  if (on) panelMounted.value = true;
});
watch(ed.mode, (m) => {
  if (m !== 'view') {
    stopAuto();
    magnifier.value = false;
    quiet.value = false;
    reflow.value = false;
    compareId.value = null;
  }
});
async function toggleReflow() {
  if (reflow.value) {
    const target = reflowFrom.value;
    reflow.value = false;
    void nextTick(() => jumpTo(target.page, target.y));
    return;
  }
  if (ed.mode.value !== 'view') {
    const ok = await modeSetters.get(props.tab.id)?.('view');
    if (!ok) return;
  }
  stopAuto();
  ed.copying.value = false;
  magnifier.value = false;
  compareId.value = null;
  reflowFrom.value = ed.mode.value === 'view' ? here() : { page: ed.current.value, y: 0 };
  reflow.value = true;
}
function leaveReflow(page: number, y: number) {
  reflow.value = false;
  void nextTick(() => jumpTo(page, y));
}
function openCompare(id: string) {
  stopAuto();
  reflow.value = false;
  ed.copying.value = false;
  magnifier.value = false;
  compareId.value = id;
}
const reviewHint = computed(() => {
  const mark = ed.review.value;
  if (!mark) return '';
  if (mark.tool === 'stamp') return `Stamp: ${mark.text}. Drag on the page to place it.`;
  if (mark.tool === 'callout') return 'Callout. Drag over the part to point to.';
  return 'Measure. Drag between two points.';
});
const imageOnly = computed(() => {
  const c = ed.contents.get(ed.current.value);
  return !!c && c.kind !== 'empty' && c.kind !== 'text' && !c.blocks.some((b) => b.text.trim());
});
const recognise = () => openPdfTool(ed, 'ocr');
watch(ed.copyRegion, async (region) => {
  if (!region) return;
  ed.copyRegion.value = null;
  ed.copying.value = false;
  const { page, area } = region,
    content = ed.contents.get(page) ?? (await ed.load(page)),
    text = content ? textInArea(content.words, area) : '';
  if (text.trim()) {
    const ok = await copyText(text);
    notify(
      ok ? 'Copied text from the page' : 'The text couldn’t be copied',
      ok ? `${plural(text.trim().split(/\s+/).length, 'word')} from page ${page + 1}` : 'Select the words and copy them instead.',
      ok ? 'info' : 'error',
    );
    return;
  }
  try {
    const p = pages.value[page];
    if (!p) throw new Error();
    const x = Math.max(0, Math.min(p.width, area.x)),
      y = Math.max(0, Math.min(p.height, area.y)),
      w = Math.max(1, Math.min(p.width - x, area.w)),
      h = Math.max(1, Math.min(p.height - y, area.h)),
      scale = Math.min(3, Math.max(0.5, 2000 / Math.max(w, h))),
      shot = await draw('tile', {
        session: ed.id,
        page,
        scale,
        x: Math.floor(x * scale),
        y: Math.floor(y * scale),
        w: Math.max(1, Math.round(w * scale)),
        h: Math.max(1, Math.round(h * scale)),
        draft: false,
        before: false,
      }),
      canvas = paint(shot),
      blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, 'image/png'));
    if (!blob || typeof ClipboardItem === 'undefined' || !navigator.clipboard?.write) throw new Error();
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
    notify('Copied area as a picture', `Page ${page + 1}`);
  } catch {
    notify(
      'This area couldn’t be copied',
      'This window can’t copy pictures, or the page couldn’t be drawn. Select words instead, or take a screenshot.',
      'error',
    );
  }
});
let size: ResizeObserver | null = null;
function visibilityChanged() {
  windowVisible.value = !document.hidden;
}
watch(
  active,
  (shown, _, cleanup) => {
    if (!shown) return;
    let checking = false;
    async function checkSource() {
      if (checking || !active.value) return;
      checking = true;
      try {
        await ed.checkSource();
      } finally {
        checking = false;
      }
    }
    window.addEventListener('focus', checkSource);
    const timer = window.setInterval(checkSource, 4000);
    void checkSource();
    cleanup(() => {
      clearInterval(timer);
      window.removeEventListener('focus', checkSource);
    });
  },
  { immediate: true },
);
function reopenSource() {
  void openFiles([props.tab.file], '', true);
  notify('Opened the file on disk again', 'Your changes stay in this tab until you close it.');
}
watch(
  () => ed.source.changed,
  (changed) => {
    if (changed) replacing.value = false;
  },
);
onMounted(() => {
  size = new ResizeObserver(() => {
    const r = root.value;
    if (!r?.clientWidth) return;
    view.w = r.clientWidth;
    view.h = r.clientHeight;
    if (fitted.value) fit(fitted.value);
  });
  if (root.value) size.observe(root.value);
  document.addEventListener('copy', copy);
  document.addEventListener('visibilitychange', visibilityChanged);
  void nextTick(() => lastPlace.restore());
});
const lastPlace = createLastPlaceTracker({
  handle: () => props.tab.session.session,
  pageCount: () => pages.value.length,
  currentPage: () => ed.current.value,
  keepRecents: () => settings.keepRecents,
  jumpTo: (page) => {
    void jumpTo(page, 0);
  },
});
if (!props.preview)
  handovers.set(props.tab.id, {
    scope: () => pdfScope(ed),
    unfinished: ed.unfinished,
    ready: ed.ready,
    markedOnly: ed.markedOnly,
    flushPosition: lastPlace.flush,
  });
watch(ed.current, (page) => {
  lastPlace.record(page);
});
watch(
  () => settings.keepRecents,
  (on) => {
    if (!on) lastPlace.dismiss();
  },
);
onBeforeUnmount(() => {
  void lastPlace.flush();
  lastPlace.dispose();
  ed.open.value = false;
  editors.delete(props.tab.id);
});
onUnmounted(() => {
  stopAuto();
  ed.speechMark.value = null;
  clearTimeout(wait);
  document.removeEventListener('visibilitychange', visibilityChanged);
  size?.disconnect();
  document.removeEventListener('copy', copy);
});
function copy(e: ClipboardEvent) {
  const s = ed.selected.value;
  if (reflow.value || compareId.value || !visible.value || !s?.text || typing(e.target)) return;
  e.clipboardData?.setData('text/plain', s.text);
  e.preventDefault();
}

// Rail
const railOpen = props.preview ? ref(true) : remembered<boolean>('pdf.pages', true),
  side = ref<'pages' | 'outline'>('pages');
watch(ed.current, (i) => {
  const el = rail.value?.children[i] as HTMLElement | undefined;
  el?.scrollIntoView({ block: 'nearest' });
});

// The inspector stays mounted to keep unplaced text, marks and form entries.
const narrow = ref(window.innerWidth < oneOnly);
const details = remembered<boolean>('pdf.inspector', false);
const collapsed = ref(false);
const inspector = computed(
  () => !props.preview && !props.task && !collapsed.value && (ed.mode.value !== 'view' || details.value || !!ed.failure.value),
);
const showRail = computed(
  () =>
    railOpen.value &&
    ed.mode.value !== 'pages' &&
    (!narrow.value || (!props.task && !inspector.value && !reader.value && !privateOpen.value)),
);
function toggleRail() {
  if (props.task && (narrow.value || ed.mode.value === 'pages')) return emit('closeTask');
  if (ed.mode.value === 'pages') {
    void modeSetters.get(props.tab.id)?.('view');
    railOpen.value = true;
    return;
  }
  if (narrow.value && !showRail.value) {
    collapsed.value = true;
    reader.value = false;
    privateNotes.value?.close();
    railOpen.value = true;
  } else railOpen.value = !railOpen.value;
}
function toggleInspector() {
  if (props.task) return emit('closeTask');
  if (ed.mode.value === 'view') {
    details.value = !inspector.value;
    collapsed.value = false;
  } else collapsed.value = !collapsed.value;
}
function resized() {
  narrow.value = window.innerWidth < oneOnly;
}
onMounted(() => window.addEventListener('resize', resized));
onBeforeUnmount(() => window.removeEventListener('resize', resized));
watch(ed.failure, (failure) => {
  if (failure) collapsed.value = false;
});

const taskPanel = useTemplateRef<HTMLElement>('taskPanel');
let previous: HTMLElement | undefined;
watch(
  () => props.tab.task?.serial,
  (on, last) => {
    if (on) {
      quiet.value = false;
      reader.value = false;
      privateNotes.value?.close();
      if (!last) previous = document.activeElement instanceof HTMLElement ? document.activeElement : undefined;
      void nextTick(() => {
        if (visible.value) taskPanel.value?.focus({ preventScroll: true });
      });
    } else if (previous) {
      const owner = previous;
      previous = undefined;
      void nextTick(() => {
        if (visible.value) (owner.isConnected && owner !== document.body ? owner : root.value)?.focus({ preventScroll: true });
      });
    }
  },
  { immediate: true },
);

// Search
const searching = ref(false),
  query = ref(''),
  matchCase = ref(false),
  whole = ref(false),
  listHits = ref(false),
  groupedHits = computed(() => groupSearchHits(ed.hits.value)),
  box = useTemplateRef<HTMLInputElement>('box');
let wait = 0;
function lookup() {
  clearTimeout(wait);
  wait = window.setTimeout(
    () => void ed.search(query.value, matchCase.value, whole.value).then((fresh) => fresh && showHit()),
    220,
  );
}
watch([query, matchCase, whole], lookup);
// An edit moves or removes matches, so they are found again without moving the page.
watch(
  () => props.tab.session.version,
  () => {
    if (searching.value && query.value) void ed.search(query.value, matchCase.value, whole.value);
  },
);
function showHit() {
  const h = ed.hits.value[ed.hit.value];
  if (h) goTo(h.page, Math.max(0, (h.areas[0]?.y ?? 0) - 120));
}
function next(by: number) {
  const n = ed.hits.value.length;
  if (!n) {
    if (query.value) lookup();
    return;
  }
  ed.hit.value = (ed.hit.value + by + n) % n;
  showHit();
}
function chooseHit(i: number) {
  ed.hit.value = i;
  showHit();
}
function openSearch() {
  searching.value = true;
  void nextTick(() => box.value?.select());
}
function closeSearch() {
  searching.value = false;
  listHits.value = false;
  query.value = '';
  void ed.search('', false, false);
  root.value?.focus();
}

// Printing and saving
const printing = ref(false);
const readerMenus = {
  File: [
    { label: 'Save as PDF', run: () => emit('savePreview') },
    { label: 'Print', run: () => (printing.value = true) },
  ],
  View: [
    { label: 'Show pages and bookmarks', run: () => (railOpen.value = !railOpen.value) },
    { label: 'Find', run: openSearch },
  ],
  Tools: [
    { label: 'Read aloud and reading tools', run: () => (reader.value = !reader.value) },
    { label: 'Add note', run: () => privateNotes.value?.open() },
  ],
};
async function present() {
  if (await ed.settle()) presenting.value = true;
}
function pair() {
  const at = ed.current.value;
  facing.value = !facing.value;
  void nextTick(() => {
    fit(fitted.value ?? 'page');
    goTo(head(at));
  });
}
const replacing = ref(false);
if (!props.preview) {
  const change = modeSetters.get(props.tab.id)!;
  modeSetters.set(props.tab.id, async (id) => {
    const ok = await change(id === 'find' ? 'view' : id);
    if (!ok) return false;
    collapsed.value = false;
    if (id === 'find') openSearch();
    return true;
  });
  if (props.tab.mode === 'find') onMounted(() => openSearch());
}
function moveFocus(event: KeyboardEvent) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  const group = event.currentTarget as HTMLElement;
  const items = [...group.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
  const index = items.indexOf(event.target as HTMLButtonElement);
  if (index < 0) return;
  const key = event.key;
  const next =
    key === 'Home'
      ? 0
      : key === 'End'
        ? items.length - 1
        : key === 'ArrowRight'
          ? (index + 1) % items.length
          : key === 'ArrowLeft'
            ? (index + items.length - 1) % items.length
            : -1;
  if (next < 0) return;
  event.preventDefault();
  items[next]?.focus();
}
async function save() {
  if (props.preview) return emit('savePreview');
  await ed.save();
}
function keys(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    if (searching.value) return closeSearch();
    if (privateOpen.value) return privateNotes.value?.close();
    if (props.task && !reader.value) return emit('closeTask');
    if (panel.value?.playing()) panel.value.stop();
    if (auto.value) stopAuto();
    if (reflow.value) toggleReflow();
    if (compareId.value) compareId.value = null;
    if (reader.value) reader.value = false;
    if (ed.copying.value) ed.copying.value = false;
    if (ed.eraser.value) ed.eraser.value = false;
    if (ed.review.value) ed.review.value = null;
    if (quiet.value) quiet.value = false;
    ed.zooming.value = false;
    ed.draft.value = ed.selection.value = ed.picked.value = ed.things.value = null;
  }
  if (props.task || reflow.value || compareId.value) return;
  if (ed.things.value && !typing(e.target) && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'd') {
    e.preventDefault();
    void duplicate(ed);
  }
  // The page grid scrolls by itself.
  if (ed.mode.value === 'pages') return;
  if (e.key === 'PageDown' && !typing(e.target)) {
    e.preventDefault();
    goTo(row(1));
  }
  if (e.key === 'PageUp' && !typing(e.target)) {
    e.preventDefault();
    goTo(row(-1));
  }
  if ((e.altKey && e.key === 'ArrowLeft') || (e.altKey && e.key === 'ArrowRight')) {
    if (typing(e.target)) return;
    e.preventDefault();
    stepTrail(e.key === 'ArrowLeft' ? -1 : 1);
  }
}
function remove() {
  if (ed.mode.value === 'pages' && ed.chosen.value.size && ed.chosen.value.size < pages.value.length)
    void ed.edit({ op: 'delete-pages', pages: [...ed.chosen.value].map((i) => i + 1).join(',') });
  else {
    const p = ed.picked.value;
    if (p?.type === 'annotation') void ed.edit({ op: 'delete-annotation', page: p.page, index: p.index });
    else if (ed.things.value && ed.mode.value === 'edit') void ed.removeThings();
  }
}
useShortcuts({
  save: () => void save(),
  'save-as': () => void save(),
  print: () => {
    printing.value = true;
  },
  find: openSearch,
  undo: () => {
    if (!props.preview) void ed.step('undo');
  },
  redo: () => {
    if (!props.preview) void ed.step('redo');
  },
  delete: () => {
    if (!props.preview && !props.task) remove();
  },
  'zoom-in': () => manual(zoom.value * 1.2),
  'zoom-out': () => manual(zoom.value / 1.2),
  'zoom-fit': () => fit('page'),
  present: () => void present(),
});
</script>
<template>
  <div
    class="editor"
    :data-studio="preview ? 'document' : 'pdf'"
    :class="{ preview, norail: !showRail, inspectorOpen: inspector, taskOpen: task, quiet }"
    @keydown="keys"
  >
    <h1 v-if="preview" class="sr">Document Studio · {{ props.tab.title }}</h1>
    <StudioHeader
      v-if="preview"
      v-show="!quiet"
      class="reader-head"
      kind="document"
      :name="tab.title"
      state="Preview"
      :menus="readerMenus"
    >
      <template #name
        ><strong class="clip" :title="tab.title">{{ tab.title }}</strong></template
      >
      <template #actions><slot name="previewActions" /></template>
      <template #toolbar>
        <button
          type="button"
          class="btn quiet"
          aria-label="Show pages and bookmarks"
          :aria-pressed="railOpen"
          @click="railOpen = !railOpen"
        >
          <AppIcon name="sidebar" :size="16" />Pages
        </button>
        <button type="button" class="btn quiet" aria-label="Print" :title="hint('print')" @click="printing = true">
          <AppIcon name="print" :size="16" />Print
        </button>
        <button
          type="button"
          class="btn quiet"
          aria-label="Read aloud and reading tools"
          :aria-pressed="reader"
          @click="reader = !reader"
        >
          <AppIcon name="audio" :size="16" />Read aloud
        </button>
        <button
          class="btn quiet"
          type="button"
          v-if="tab.session.info.type === 'pdf'"
          aria-label="Add note"
          :aria-expanded="privateOpen"
          @click="privateNotes?.open()"
        >
          <AppIcon name="book" :size="16" />Add note
        </button>
        <button v-if="linked" type="button" class="btn quiet" @click="backToNote(tab.file.handle)">Back to note</button>
        <SendTo
          v-if="!privateOpen && tab.session.info.type === 'pdf'"
          :file="tab.file"
          :session="tab.session"
          :page="(ed.selected.value?.page ?? ed.current.value) + 1"
          :quote="ed.selected.value?.text"
        />
        <span class="grow" /><button type="button" class="btn quiet" :title="hint('find')" @click="openSearch">
          <AppIcon name="search" :size="16" />Find
        </button>
      </template>
    </StudioHeader>
    <PdfHeader
      v-else
      v-show="!quiet"
      class="reader-head"
      :rail="showRail"
      :task="task"
      :inspector="inspector"
      :private-open="privateOpen"
      :reader="reader"
      @toggle-rail="toggleRail"
      @toggle-inspector="toggleInspector"
      @toggle-reader="reader = !reader"
      @notes="privateNotes?.open()"
      @find="openSearch"
      @save="save"
      @replace="replacing = true"
      @print="printing = true"
    >
      <button v-if="linked" type="button" class="btn quiet" @click="backToNote(tab.file.handle)">Back to note</button>
    </PdfHeader>
    <nav v-if="showRail" class="rail" aria-label="Pages and bookmarks">
      <div class="seg" role="tablist" aria-label="Navigation" @keydown="moveFocus">
        <button
          type="button"
          role="tab"
          :id="prefix + 'rail-pages'"
          :aria-controls="prefix + 'panel-pages'"
          :tabindex="side === 'pages' ? 0 : -1"
          :aria-selected="side === 'pages'"
          aria-label="Pages"
          title="Pages"
          @click="side = 'pages'"
        >
          <AppIcon name="grid" :size="18" /><span class="rail-word">Pages</span></button
        ><button
          type="button"
          role="tab"
          :id="prefix + 'rail-outline'"
          :aria-controls="prefix + 'panel-outline'"
          :tabindex="side === 'outline' ? 0 : -1"
          :aria-selected="side === 'outline'"
          aria-label="Bookmarks"
          title="Bookmarks"
          @click="side = 'outline'"
        >
          <AppIcon name="bookmark" :size="18" /><span class="rail-word">Bookmarks</span>
        </button>
      </div>
      <div
        v-show="side === 'pages'"
        ref="rail"
        :id="prefix + 'panel-pages'"
        role="tabpanel"
        :aria-labelledby="prefix + 'rail-pages'"
        class="thumbs scroll"
      >
        <button
          v-for="(p, i) in pages"
          :key="i"
          type="button"
          :class="{ on: ed.current.value === i }"
          :aria-label="`Page ${i + 1}`"
          :aria-current="ed.current.value === i || undefined"
          @click="goTo(i)"
        >
          <span
            class="mini"
            :style="{
              width: `${p.width * Math.min(118 / p.width, 150 / p.height)}px`,
              height: `${p.height * Math.min(118 / p.width, 150 / p.height)}px`,
            }"
            ><TileSurface
              thumbnail
              :session="ed.id"
              :version="props.tab.session.version"
              :page="i"
              :width="p.width"
              :height="p.height"
              :zoom="Math.min(118 / p.width, 150 / p.height)"
              :root="rail"
              :label="`Page ${i + 1}`" /></span
          ><span class="num">{{ p.label ?? i + 1 }}</span>
        </button>
      </div>
      <div
        v-show="side === 'outline'"
        class="bookmarks"
        :id="prefix + 'panel-outline'"
        role="tabpanel"
        :aria-labelledby="prefix + 'rail-outline'"
      >
        <BookmarkPanel v-if="side === 'outline'" :read-only="preview" />
      </div>
    </nav>
    <div class="centre">
      <!-- A task owns its page selection. Keep the grid and its scroll position for the return. -->
      <PagesGrid v-if="ed.mode.value === 'pages'" v-show="!task" />
      <ReflowView v-if="reflow" :start-page="reflowFrom.page" :start-y="reflowFrom.y" @leave="leaveReflow" />
      <LinkedCompare v-if="compareId" :other-id="compareId" @close="compareId = null" />
      <div
        v-show="(ed.mode.value !== 'pages' || task) && !reflow && !compareId"
        ref="root"
        class="pages scroll"
        tabindex="0"
        aria-label="Document"
        @scroll.passive="scrolled"
        @wheel="wheel"
        @pointerdown="auto && stopAuto()"
      >
        <div class="all" :style="{ height: `${total}px`, minWidth: `${widest * zoom + 40}px` }">
          <div
            v-for="i in seen"
            :key="i"
            class="slot"
            :style="{ top: `${tops[i]}px`, transform: `translateX(${places[i]?.shift ?? 0}px)` }"
          >
            <PageView :page="i" :zoom="zoom" :root="root" />
          </div>
        </div>
      </div>
      <div v-if="searching && !reflow && !compareId" class="finder-wrap">
        <form class="finder" role="search" @submit.prevent="next(1)" @keydown.esc.stop="closeSearch">
          <input
            ref="box"
            v-model="query"
            class="input"
            aria-label="Find in document"
            placeholder="Find in document"
            @keydown.enter.shift.prevent="next(-1)"
          /><span class="muted num" role="status">{{
            query
              ? ed.searching.value && !ed.hits.value.length
                ? 'Searching…'
                : ed.hits.value.length
                  ? `${ed.hit.value + 1} of ${ed.hits.value.length}`
                  : 'No matches'
              : ''
          }}</span
          ><button type="button" class="chip" :aria-pressed="matchCase" title="Match case" @click="matchCase = !matchCase">
            Aa</button
          ><button type="button" class="chip" :aria-pressed="whole" title="Whole words" @click="whole = !whole">Word</button
          ><button
            type="button"
            class="chip"
            :aria-pressed="listHits"
            :disabled="!ed.hits.value.length"
            title="Show all matches by page"
            @click="listHits = !listHits"
          >
            Pages</button
          ><button type="button" class="icon-btn" aria-label="Previous match" @click="next(-1)">
            <AppIcon name="up" :size="16" /></button
          ><button type="submit" class="icon-btn" aria-label="Next match"><AppIcon name="down" :size="16" /></button
          ><button type="button" class="icon-btn" aria-label="Close search" title="Close search" @click="closeSearch">
            <AppIcon name="close" :size="16" />
          </button>
        </form>
        <div v-if="listHits && groupedHits.length" class="results scroll" aria-label="Search results by page">
          <section v-for="g in groupedHits" :key="g.page">
            <h4>Page {{ label(g.page) }}</h4>
            <button
              v-for="item in g.items"
              :key="item.index"
              type="button"
              :class="{ on: item.index === ed.hit.value }"
              :aria-current="item.index === ed.hit.value || undefined"
              @click="chooseHit(item.index)"
            >
              <span class="muted num">{{ item.index + 1 }}</span>
              <span class="clip">{{ item.hit.context }}</span>
            </button>
          </section>
        </div>
      </div>
      <div v-if="!preview && imageOnly && ed.mode.value === 'view' && !quiet && !reflow && !compareId" class="ocr-hint note">
        <AppIcon name="scan-text" :size="18" />
        <span
          >This page has no readable text. <button type="button" class="link" @click="recognise">Recognise text</button> to
          search, copy or hear it.</span
        >
      </div>
      <div v-if="ed.source.changed && !quiet" class="source-change" role="alert">
        <AppIcon name="warning" :size="18" />
        <p class="grow">
          {{
            ed.source.missing
              ? 'The file was moved or deleted on disk. Your changes are still here.'
              : 'The file on disk changed after you opened it. Your changes are still here and the original won’t be replaced.'
          }}
        </p>
        <button
          type="button"
          class="btn"
          :disabled="!props.tab.session.undo || !props.tab.session.samePages"
          @click="ed.comparing.value = ed.comparing.value === null ? 0.5 : null"
        >
          Compare
        </button>
        <button type="button" class="btn" @click="save()">Save a working copy</button>
        <button type="button" class="btn primary" @click="reopenSource">Open the file again</button>
      </div>
      <div v-if="lastPlace.resumed.value !== null && !quiet && !reflow && !compareId" class="resume-pill" role="status">
        <span>Continued at page {{ label(lastPlace.resumed.value) }}</span>
        <button type="button" class="link" @click="lastPlace.backToFirst()">Back to page 1</button>
        <button type="button" class="icon-btn" aria-label="Dismiss" @click="lastPlace.dismiss()">
          <AppIcon name="close" :size="14" />
        </button>
      </div>
      <div v-if="ed.busy.value" class="busy">
        <div class="progress unknown"><i /></div>
      </div>
    </div>
    <PdfInspector v-if="!preview" v-show="inspector" :inert="privateOpen" />
    <aside v-if="task" ref="taskPanel" class="pdf-task scroll" tabindex="-1" aria-label="PDF task">
      <button
        type="button"
        class="icon-btn close-task"
        aria-label="Close panel"
        title="Close panel (Escape)"
        @click="emit('closeTask')"
      >
        <AppIcon name="close" :size="18" />
      </button>
      <slot name="task" :ed="ed" />
    </aside>
    <PrivateNotes v-if="tab.session.info.type === 'pdf'" ref="privateNotes" @visible="privateOpen = $event">
      <template #link="{ page }"
        ><AddToNote
          :file="tab.file"
          :session="tab.session"
          :page="page + 1"
          :quote="ed.selected.value?.page === page ? ed.selected.value.text : undefined"
      /></template>
    </PrivateNotes>
    <StatusBar class="status num">
      <form class="jump" @submit.prevent="leap">
        <label
          >Page
          <input
            :value="jump ?? label(ed.current.value)"
            aria-label="Go to page"
            autocomplete="off"
            :size="Math.max(3, label(ed.current.value).length)"
            @focus="($event.target as HTMLInputElement).select()"
            @input="jump = ($event.target as HTMLInputElement).value"
            @blur="jump = null" /></label
        ><span>{{ labelled ? `(${ed.current.value + 1} of ${pages.length})` : `of ${pages.length}` }}</span>
      </form>
      <div class="trail" role="group" aria-label="View history">
        <button type="button" aria-label="Go back" title="Go back (Alt+Left)" :disabled="!canBack" @click="stepTrail(-1)">
          <AppIcon name="left" :size="14" /></button
        ><button
          type="button"
          aria-label="Go forward"
          title="Go forward (Alt+Right)"
          :disabled="!canForward"
          @click="stepTrail(1)"
        >
          <AppIcon name="chevron" :size="14" />
        </button>
      </div>
      <span v-if="ed.zooming.value" role="status">Drag over the part to enlarge</span
      ><span v-if="ed.copying.value" role="status">Drag over the part to copy</span
      ><span v-if="ed.eraser.value" role="status">Click a drawing to remove it</span
      ><span v-if="ed.review.value" role="status">{{ reviewHint }}</span
      ><span v-if="ed.selected.value">{{ plural(ed.selected.value.text.split(/\s+/).length, 'word') }} selected</span
      ><button v-if="ed.speechMark.value" type="button" class="link" @click="panel?.stop()">Stop reading aloud</button
      ><span v-if="auto" role="status">Auto-scrolling</span>
      <template #right>
        <div class="zoom">
          <button type="button" aria-label="Zoom out" title="Zoom out" @click="manual(zoom / 1.2)">
            <AppIcon name="minus" :size="14" /></button
          ><button type="button" title="Actual size" @click="manual(PX)">{{ Math.round((zoom / PX) * 100) }}%</button
          ><button type="button" aria-label="Zoom in" title="Zoom in" @click="manual(zoom * 1.2)">
            <AppIcon name="plus" :size="14" /></button
          ><button
            type="button"
            title="Drag over a part of the page to enlarge it"
            :aria-pressed="ed.zooming.value"
            :disabled="ed.mode.value === 'pages'"
            @click="ed.zooming.value = !ed.zooming.value"
          >
            Area</button
          ><button type="button" :aria-pressed="fitted === 'width'" @click="fit('width')">Width</button
          ><button type="button" :aria-pressed="fitted === 'page'" @click="fit('page')">Page</button
          ><button type="button" :aria-pressed="facing" title="Two pages side by side, cover alone" @click="pair">
            Two pages</button
          ><button type="button" :aria-pressed="quiet" title="Hide panels for reading" @click="quiet = !quiet">
            {{ quiet ? 'Leave focus' : 'Focus' }}</button
          ><button type="button" :title="hint('present')" @click="present">Full screen</button>
        </div>
      </template>
    </StatusBar>
    <ReaderPanel
      v-if="panelMounted"
      v-show="reader"
      ref="panel"
      :quiet="quiet"
      :image-only="imageOnly"
      :copying="ed.copying.value"
      :magnifier="magnifier"
      :auto-scroll="auto"
      :auto-speed="autoSpeed"
      :reflow="reflow"
      @close="reader = false"
      @focus="quiet = !quiet"
      @recognise="recognise"
      @reflow="toggleReflow"
      @compare="openCompare"
      @update:copying="ed.copying.value = $event"
      @update:magnifier="magnifier = $event"
      @update:auto-scroll="auto = $event"
      @update:auto-speed="autoSpeed = $event"
    />
    <MagnifierLens v-if="magnifier && ed.mode.value === 'view'" :root="root" />
    <PresentView
      v-if="presenting"
      :session="ed.id"
      :version="props.tab.session.version"
      :pages="pages"
      :from="ed.current.value"
      @close="
        presenting = false;
        goTo($event);
      "
    />
    <PrintDialog
      v-if="printing"
      :offer-imposition="!preview"
      @close="printing = false"
      @impose="
        printing = false;
        openPdfTool(ed, 'imposition');
      "
    />
    <ModalDialog v-if="ed.askRedaction.value" title="Marked content is not removed yet" @close="ed.askRedaction.value?.('cancel')"
      ><p class="muted">
        {{ plural(ed.marks.value.length, 'area is', 'areas are') }} marked for redaction. What lies under a mark can still be read
        until it is removed. Only marked pages become pictures. Other pages usually keep their text. Check them for the same
        information before sharing.
      </p>
      <div class="actions">
        <button type="button" class="btn" autofocus @click="ed.askRedaction.value?.('cancel')">Cancel</button
        ><button type="button" class="btn danger" @click="ed.askRedaction.value?.('keep')">Continue without removing</button
        ><button type="button" class="btn primary" @click="ed.askRedaction.value?.('remove')">Remove, then continue</button>
      </div></ModalDialog
    >
    <ModalDialog v-if="replacing" title="Replace the original file?" @close="replacing = false"
      ><p class="muted">
        The version of <strong>{{ props.tab.title }}</strong> on disk will be overwritten and can’t be brought back. Choose the
        same file in the next step to confirm.
      </p>
      <div class="actions">
        <button
          type="button"
          class="btn danger"
          @click="
            replacing = false;
            ed.save(true);
          "
        >
          Replace original…</button
        ><button
          type="button"
          class="btn primary"
          autofocus
          @click="
            replacing = false;
            save();
          "
        >
          Save a copy instead
        </button>
      </div></ModalDialog
    >
  </div>
</template>
<style scoped>
.editor {
  position: relative;
  height: 100%;
  display: grid;
  --left-pane: 176px;
  --right-pane: 0px;
  grid-template: auto minmax(0, 1fr) auto / var(--left-pane) minmax(0, 1fr) var(--right-pane);
}
.editor.inspectorOpen {
  --right-pane: 296px;
}
.editor.taskOpen {
  --right-pane: clamp(340px, 31vw, 440px);
}
.norail {
  --left-pane: 0px;
}
.rail {
  grid-column: 1;
  grid-row: 2;
}
.centre {
  grid-column: 2;
  grid-row: 2;
}
.editor > :deep(.inspector),
.pdf-task {
  grid-column: 3;
  grid-row: 2;
  min-width: 0;
}
.pdf-task {
  position: relative;
  border-left: 1px solid var(--line);
  background: var(--panel);
}
.close-task {
  position: absolute;
  right: var(--gap-2);
  top: var(--gap-2);
  z-index: 1;
}
.editor.quiet {
  grid-template: minmax(0, 1fr) auto / minmax(0, 1fr);
}
.editor.quiet .rail,
.editor.quiet > :deep(.inspector),
.editor.quiet .pdf-task {
  display: none;
}
.editor.quiet .centre {
  grid-column: 1;
  grid-row: 1;
}
.editor.quiet .status {
  grid-column: 1;
  grid-row: 2;
}
.rail {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--panel);
  border-right: 1px solid var(--line);
}
.rail > .seg {
  margin: 10px 10px 6px;
}
.bookmarks {
  display: flex;
  flex-direction: column;
  min-height: 0;
  flex: 1;
}
.rail .seg button {
  padding: 0 4px;
  font-size: 13px;
}
.rail .seg svg {
  display: none;
  margin: 0 auto;
}
.thumbs {
  flex: 1;
  padding: 6px 10px 14px;
  display: grid;
  gap: 4px;
  align-content: start;
}
.thumbs button {
  display: grid;
  justify-items: center;
  gap: 6px;
  padding: 9px 0 5px;
  border-radius: 10px;
  font-size: 12.5px;
  color: var(--muted);
}
.thumbs button:hover {
  background: var(--sunken);
}
.thumbs .on {
  background: var(--tint);
  color: var(--tint-ink);
  font-weight: 600;
}
.mini {
  display: block;
  box-shadow:
    0 0 0 1px rgb(0 0 0 / 0.12),
    var(--shadow-1);
  pointer-events: none;
}
.centre {
  position: relative;
  min-width: 0;
  min-height: 0;
  background: var(--stage);
}
.pages {
  position: absolute;
  inset: 0;
}
.pages:focus-visible {
  outline-offset: -3px;
}
.all {
  position: relative;
}
.slot {
  position: absolute;
  left: 0;
  right: 0;
  display: grid;
  justify-content: center;
}
.finder-wrap {
  position: absolute;
  right: 18px;
  top: 12px;
  z-index: 5;
  display: grid;
  gap: 6px;
  justify-items: end;
  max-width: calc(100% - 24px);
}
.finder {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 6px;
  border-radius: 12px;
  background: var(--raised);
  box-shadow: var(--shadow-2);
  border: 1px solid var(--line);
  max-width: 100%;
}
.finder .input {
  width: 210px;
  min-width: 80px;
}
.finder .muted {
  min-width: 74px;
  text-align: center;
  font-size: 13px;
}
.chip {
  height: 28px;
  padding: 0 8px;
  border-radius: 7px;
  font-size: 12.5px;
  color: var(--muted);
}
.chip[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.chip:disabled {
  opacity: 0.45;
}
.results {
  width: min(340px, 100%);
  max-height: 320px;
  padding: 6px;
  border-radius: 12px;
  background: var(--raised);
  box-shadow: var(--shadow-2);
  border: 1px solid var(--line);
  display: grid;
  gap: 4px;
}
.results section {
  display: grid;
  gap: 1px;
}
.results h4 {
  padding: 5px 7px 3px;
  font-size: 12px;
  font-weight: 600;
  color: var(--muted);
}
.results button {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  align-items: baseline;
  gap: 8px;
  padding: 6px 7px;
  border-radius: 7px;
  text-align: left;
  font-size: 12.5px;
}
.results button:hover {
  background: var(--sunken);
}
.results button.on {
  background: var(--tint);
  color: var(--tint-ink);
}
.source-change {
  position: absolute;
  left: 14px;
  right: 14px;
  top: 12px;
  z-index: 6;
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  padding: 9px 12px;
  border: 1px solid color-mix(in srgb, var(--warn) 35%, var(--line));
  border-radius: 12px;
  background: var(--warn-tint);
  color: var(--warn);
  box-shadow: var(--shadow-2);
  font-size: 13px;
}
.source-change > svg {
  flex: none;
}
.source-change p {
  min-width: 180px;
}
.ocr-hint {
  position: absolute;
  left: 12px;
  bottom: 12px;
  z-index: 4;
  max-width: 380px;
  display: flex;
  align-items: start;
  gap: 8px;
  font-size: 13px;
}
.resume-pill {
  position: absolute;
  left: 50%;
  bottom: 14px;
  transform: translateX(-50%);
  z-index: 5;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 10px 6px 14px;
  border-radius: 999px;
  background: var(--raised);
  color: var(--ink);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-2);
  font-size: 13px;
  white-space: nowrap;
}
.resume-pill .icon-btn {
  width: 24px;
  height: 24px;
}
.busy {
  position: absolute;
  left: 0;
  right: 0;
  top: 0;
  z-index: 6;
}
.busy .progress {
  height: 3px;
  border-radius: 0;
}
.status {
  grid-column: 1/-1;
  min-width: 0;
}
.status :deep(.right) {
  overflow-x: auto;
}
.status :deep(.facts) {
  overflow-x: auto;
  gap: var(--gap-2);
}
.trail {
  display: flex;
  align-items: center;
}
.trail button {
  height: 24px;
  width: 24px;
  display: grid;
  place-items: center;
  border-radius: 6px;
}
.trail button:hover:not(:disabled) {
  background: var(--sunken);
  color: var(--ink);
}
.trail button:disabled {
  opacity: 0.4;
}
.jump {
  display: flex;
  align-items: center;
  gap: 5px;
}
.jump input {
  height: 24px;
  padding: 0 4px;
  text-align: center;
  border: 1px solid var(--line);
  border-radius: 6px;
  background: var(--sunken);
  color: var(--ink);
}
.zoom {
  display: flex;
  align-items: center;
}
.zoom button {
  height: 24px;
  min-width: 26px;
  display: grid;
  place-items: center;
  padding: 0 7px;
  border-radius: 6px;
}
.zoom button:hover {
  background: var(--sunken);
  color: var(--ink);
}
.zoom [aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
}
@media (max-width: 1100px) {
  .editor:not(.norail) {
    --left-pane: 148px;
  }
  .editor.inspectorOpen {
    --right-pane: 264px;
  }
  .rail .seg svg {
    display: block;
  }
  .rail-word {
    display: none;
  }
}
@media (max-width: 760px) {
  .editor:not(.quiet):is(.taskOpen, .inspectorOpen) {
    grid-template-rows: max-content minmax(100px, 2fr) minmax(160px, 3fr) auto;
    --right-pane: 0px;
    overflow-y: auto;
  }
  .editor > :deep(.inspector),
  .editor .pdf-task {
    grid-column: 1/-1;
    grid-row: 3;
  }
}
.reader-head {
  grid-column: 1/-1;
  z-index: 6;
}
.reader-head strong {
  font-size: 17px;
}
@media (min-width: 1100px) {
  .editor.preview:has(> .private-notes) .centre {
    margin-right: 296px;
  }
}
</style>
