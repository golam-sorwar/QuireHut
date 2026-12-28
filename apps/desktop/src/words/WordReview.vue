<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Warning } from '@/bindings/Warning';
import { call, asError } from '@/lib/bridge';
import { explain, note } from '@/lib/format';
import { label as keyLabel, useShortcuts } from '@/lib/shortcuts';
import type { MenuEntry } from '@/components/work/action';
import { alignItems, highlightItems, spacingItems, styleItems, textItems, type Formatting } from './formatting';
import { savers, unsaved, settings } from '@/lib/store';
import StatusBar from '@/components/work/StatusBar.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import { remembered, usePanels } from '@/components/work/panels';
import StudioHeader from '@/components/work/StudioHeader.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import AppIcon from '@/components/AppIcon.vue';
import Letters from './Letters.vue';
import type { WordInput } from './inbox';
import {
  blockStyle,
  display,
  fromInput,
  mergeLook,
  pageStyle,
  paragraph,
  tableBlock,
  type Appearance,
  type Picture,
} from './layout';
import WordTable from './WordTable.vue';
import WordPicture from './WordPicture.vue';
import WordFormat from './WordFormat.vue';
import WordPages from './WordPages.vue';
import WordPaper from './WordPaper.vue';
import { useWordRecovery } from './recovery';
import {
  pieceAt,
  cut,
  rangeStyle,
  valid,
  markers,
  merge,
  pasteAt,
  pasteBlocks,
  split,
  spliceText,
  type Mark,
  type Span,
} from './runs';
import { selection, place } from './selection';
import WordLine from './WordLine.vue';
import { allowedLink } from './clipboard';
import { compare, edit, replaceMatches, resolve, track, type Block, type BlockLook, type Look, type Review } from './review';

const props = defineProps<{ id: string; file?: OpenedFile; input?: WordInput }>();
const emit = defineEmits<{ close: [] }>();
const letters = ref(false),
  settingPaper = ref(false);
function initials(name?: string) {
  return (name?.trim() || 'Reviewer')
    .split(/\s+/u)
    .slice(0, 2)
    .map((part) => Array.from(part)[0])
    .join('')
    .toLocaleUpperCase();
}
function moment(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.valueOf()) ? '' : date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
}
const title = computed(
  () => props.file?.name ?? (props.input?.name ? props.input.name.replace(/\.docx$/i, '') + '.docx' : 'Untitled.docx'),
);
const pages = ref(false),
  replacement = ref(''),
  confirmation = ref(false);
const copied = shallowRef<Appearance>();
const mode = ref('edit'),
  index = ref(0),
  message = ref(''),
  busy = ref(false),
  leave = ref(false);
const panels = usePanels('document', ['outline', 'review']);
const rail = computed({ get: () => panels.state.outline.value, set: (on) => panels.set('outline', on) });
const panel = computed({ get: () => panels.state.review.value, set: (on) => panels.set('review', on) });
const kept = remembered<number>('document.zoom', 100),
  narrowed = ref<number>();
/** The person's own zoom. In a narrow window a page is made smaller to fit, without forgetting that choice. */
const zoom = computed({
  get: () => narrowed.value ?? kept.value,
  set: (n: number) => {
    narrowed.value = undefined;
    kept.value = n;
  },
});
const canvas = ref<HTMLElement>();
/** The zoom at which the whole width of the paper can be seen. */
function widest() {
  const room = canvas.value;
  if (!room?.clientWidth) return;
  const edges = getComputedStyle(room);
  const free = room.clientWidth - parseFloat(edges.paddingLeft) - parseFloat(edges.paddingRight);
  return Math.max(50, Math.min(200, Math.floor((free * 100) / parseFloat(String(paperStyle.value.width)))));
}
function fitWidth() {
  zoom.value = widest() ?? zoom.value;
}
let resized: ResizeObserver | undefined;
onMounted(() => {
  if (typeof ResizeObserver === 'undefined' || !canvas.value) return;
  let before = 0;
  resized = new ResizeObserver(() => {
    // A scroll bar that comes or goes also changes the room, but it must not undo a chosen zoom.
    const wide = canvas.value?.offsetWidth ?? 0;
    if (wide === before) return;
    before = wide;
    narrow();
  });
  resized.observe(canvas.value);
});
function narrow() {
  const most = widest();
  narrowed.value = most && kept.value <= 100 && most < kept.value ? most : undefined;
}
onBeforeUnmount(() => resized?.disconnect());
const draft = ref(''),
  query = ref(''),
  page = ref<HTMLElement>(),
  shell = ref<HTMLElement>();
const loaded = shallowRef<Review>(),
  blocks = shallowRef<Block[]>([]),
  saved = shallowRef<Block[]>([]);
interface HistoryEntry {
  blocks: Block[];
  index: number;
  selection?: Span;
}
const historyEntry = (): HistoryEntry => ({ blocks: blocks.value, index: index.value, selection: span.value });
const back = shallowRef<HistoryEntry[]>([]),
  forward = shallowRef<HistoryEntry[]>([]);
const selected = computed(() => blocks.value[index.value]);
const changes = computed(() =>
  blocks.value.map((block, i) => ({ block, i })).filter(({ block }) => block.before !== undefined || block.comment),
);
const pending = computed(() => changes.value.filter(({ block }) => block.before !== undefined).length);
const paragraphs = computed(() => blocks.value.filter((b) => !b.table && !b.picture).length);
const words = computed(() => blocks.value.reduce((sum, b) => sum + (b.text.match(/\S+/gu)?.length ?? 0), 0));
const list = computed(() =>
  blocks.value
    .map((block, i) => ({ block, i }))
    .filter(({ block, i }) => (query.value ? block.text.toLowerCase().includes(query.value.toLowerCase()) : block.heading || !i)),
);
const dirty = computed(() => blocks.value !== saved.value || !!draft.value.trim());
const { available, issue, resume, discard } = useWordRecovery<{
  revision: string;
  blocks: Block[];
  draft: string;
  index: number;
}>(
  props,
  () =>
    loaded.value && dirty.value
      ? { revision: loaded.value.revision, blocks: blocks.value, draft: draft.value, index: index.value }
      : null,
  (value) => {
    if (value.revision !== loaded.value?.revision || !value.blocks.length || !value.blocks[value.index]) {
      message.value = 'This file has changed. Its recovery copy cannot be applied safely.';
      return;
    }
    change(value.blocks);
    index.value = value.index;
    draft.value = value.draft;
    message.value = 'Recovered your changes. Save a copy to keep them.';
    focus(index.value);
  },
);
const ready = computed(() => !!loaded.value && !busy.value);
const status = computed(() =>
  busy.value
    ? 'Working…'
    : dirty.value
      ? 'Unsaved copy'
      : savedOnce.value
        ? 'Copy saved'
        : props.file
          ? 'Original unchanged'
          : 'New document',
);
const savedOnce = ref(false);
let alive = true;
const read = async (file?: OpenedFile) =>
  (await call('runTool', { kind: 'words.read', handles: file ? [file.handle] : [], params: {} })) as Review;
function error(e: unknown) {
  const problem = explain(asError(e));
  message.value = problem.title + ' ' + problem.next;
}
onMounted(async () => {
  busy.value = true;
  try {
    const doc = await read(props.file);
    if (!alive) return;
    loaded.value = doc;
    saved.value = doc.blocks;
    // The margin opens by itself only for a file that has something in it.
    if (doc.notes?.length || doc.blocks.some((b) => b.before !== undefined || b.comment)) panels.set('review', true, false);
    blocks.value = props.input ? fromInput(props.input) : doc.blocks;
    if (props.input?.lettersFrom) letters.value = true;
    index.value = Math.max(0, blocks.value.findIndex(paragraph));
    busy.value = false;
    if (!blocks.value.length) append();
    if (!props.file) focus(index.value);
  } catch (e) {
    error(e);
  } finally {
    busy.value = false;
  }
});
function change(next: Block[]) {
  if (busy.value) return;
  if (next.length > 10000) {
    message.value = 'Keep this document under 10,000 paragraphs and objects.';
    return;
  }
  if (next[0] !== blocks.value[0] && next[0]) {
    const first = blocks.value[0];
    if (first?.paper && !next[0].paper) next[0] = { ...next[0], paper: first.paper };
    if (first?.section && !next[0].section) next[0] = { ...next[0], section: first.section };
  }
  back.value = [...back.value.slice(-199), historyEntry()];
  forward.value = [];
  blocks.value = next;
  message.value = '';
}
function replace(i: number, b: Block) {
  const next = blocks.value.slice();
  next[i] = { ...b, source: blocks.value[i]?.source };
  change(next);
}
function input(text: string) {
  const block = selected.value;
  if (!block || busy.value) return;
  const next = edit(block, text, mode.value === 'suggest', settings.author);
  if (next !== block) replace(index.value, next);
  if (next.before !== undefined && !pages.value) panel.value = true;
}
function undo(redo = false) {
  const from = redo ? forward : back,
    to = redo ? back : forward;
  if (busy.value || !from.value.length) return;
  const entry = from.value.at(-1)!;
  if (draft.value.trim() && (entry.blocks.length <= index.value || entry.index !== index.value)) {
    message.value = 'Add or clear the comment before removing its paragraph.';
    panel.value = true;
    return;
  }
  to.value = [...to.value, historyEntry()];
  blocks.value = entry.blocks;
  from.value = from.value.slice(0, -1);
  index.value = Math.min(entry.index, blocks.value.length - 1);
  span.value = entry.selection;
  const sel = entry.selection;
  if (sel && sel.start === index.value && sel.end === index.value && paragraph(selected.value)) {
    const indexBefore = index.value;
    void nextTick(() => {
      if (index.value !== indexBefore) return;
      const target = page.value?.querySelector<HTMLElement>('[data-at="' + indexBefore + '"]');
      if (!target) return;
      if (document.activeElement?.closest('[data-at]')) target.focus();
      place(target, sel.from, sel.to);
    });
  }
}
function focus(i: number, offset?: number, end = offset) {
  if (i !== index.value && draft.value.trim()) {
    message.value = 'Add or clear the comment before switching paragraphs.';
    return;
  }
  index.value = i;
  const at = offset ?? blocks.value[i]?.text.length ?? 0;
  span.value = { start: i, end: i, from: at, to: end ?? at };
  void nextTick(() => {
    const target = page.value?.querySelector<HTMLElement>('[data-at="' + i + '"]');
    target?.focus();
    if (target) place(target, at, end ?? at);
    target?.scrollIntoView?.({ block: 'nearest' });
  });
}
function append() {
  if (draft.value.trim()) {
    message.value = 'Finish your comment first.';
    return;
  }
  change([...blocks.value, { text: '', locked: false }]);
  focus(blocks.value.length - 1);
}
const canFormat = computed(() => ready.value && paragraph(selected.value));
const span = shallowRef<Span>();
const bullet = computed(() => markers(blocks.value));
const currentSetup = computed(() => blocks.value[0]?.section ?? blocks.value[0]?.paper ?? loaded.value?.setup);
const normalLook = computed<Look | undefined>(() => loaded.value?.styles?.normal);
const paperStyle = computed(() => pageStyle(loaded.value?.styles?.page, currentSetup.value, normalLook.value));
/** Another paper can be wider than the one before. */
watch(() => String(paperStyle.value.width), narrow, { flush: 'post' });
function blockLookOf(b: Block): BlockLook | undefined {
  return b.source !== undefined ? (loaded.value?.styles?.blocks?.[b.source] ?? undefined) : undefined;
}
function paraLookOf(b: Block): Look {
  const bl = blockLookOf(b);
  const run = !b.runs?.length && b.origin !== undefined ? bl?.runs?.[b.origin] : undefined;
  return mergeLook(mergeLook(normalLook.value, bl?.para), run);
}
const activeFormat = computed(() => {
  const b = selected.value;
  if (!b?.runs?.length) return b;
  const at = span.value?.from ?? 0;
  return { ...b, format: { ...b.format, ...pieceAt(b, at).format } };
});
function capture(event: Event) {
  const el = event.target as HTMLElement;
  const range = selection(el, index.value);
  if (range) span.value = range;
}
function current(): Span {
  const i = index.value;
  const fallback = selected.value?.text.length ?? 0;
  return span.value && span.value.start <= i && span.value.end >= i
    ? span.value
    : { start: i, end: i, from: fallback, to: fallback };
}
function activeRange() {
  const s = current();
  if (s.start === s.end && s.from === s.to) return { ...s, from: 0, to: selected.value?.text.length ?? 0 };
  return s;
}
function blocked() {
  message.value = 'Choose editable paragraphs without comments or pending suggestions.';
}
function mark(style: Mark) {
  const range = activeRange();
  const next = rangeStyle(blocks.value, range, style);
  if (!next) return blocked();
  change(next);
  const s = current();
  if (s.start === s.end && document.activeElement?.closest('.writer [data-at]')) focus(s.start, s.from, s.to);
}
function format(b: Block) {
  const s = activeRange();
  if (!valid(blocks.value, s)) return blocked();
  const next = blocks.value.slice();
  for (let i = s.start; i <= s.end; i++) {
    const block = next[i]!;
    if (!b.format) {
      next[i] = { ...block, format: undefined, runs: block.runs?.map((p) => ({ ...p, format: undefined })) };
    } else {
      const { size, bold } = b.format;
      next[i] = {
        ...block,
        heading: b.heading,
        format: { ...block.format, size, bold },
        runs: block.runs?.map((p) => ({ ...p, format: { ...p.format, size, bold } })),
      };
    }
  }
  change(next);
}
function listStyle(kind: 'bullet' | 'number' | 'deeper' | 'less') {
  const s = activeRange();
  if (!valid(blocks.value, s)) return blocked();
  change(
    blocks.value.map((b, i) => {
      if (i < s.start || i > s.end) return b;
      const level = b.list?.level ?? 0;
      if (kind === 'deeper' || kind === 'less')
        return {
          ...b,
          list:
            kind === 'less' && !level
              ? undefined
              : { kind: b.list?.kind ?? 'bullet', level: Math.min(8, level + (kind === 'deeper' ? 1 : -1)) },
        };
      return { ...b, list: b.list?.kind === kind ? undefined : { kind, level } };
    }),
  );
}
function choose(i: number, event: MouseEvent) {
  if (event.shiftKey && paragraph(selected.value)) {
    extend(i);
    return;
  }
  const el = event.currentTarget as HTMLElement;
  const range = selection(el, i);
  focus(i, range?.from, range?.to);
}
function extend(i: number) {
  const s = current(),
    anchor = index.value;
  const range: Span =
    i < anchor
      ? { start: i, end: anchor, from: 0, to: s.end === anchor ? s.to : s.from }
      : { start: anchor, end: i, from: s.start === anchor ? s.from : s.to, to: blocks.value[i]?.text.length ?? 0 };
  if (!valid(blocks.value, range)) return blocked();
  span.value = range;
  page.value?.querySelector('[data-at="' + i + '"]')?.scrollIntoView?.({ block: 'nearest' });
}
function insertItems(items: Block[]) {
  if (!ready.value || !items.length || draft.value.trim()) return;
  const s = current(),
    next = blocks.value.slice();
  let i = s.start;
  if (!paragraph(selected.value)) {
    next.splice(++i, 0, ...items);
  } else {
    if (!valid(next, s, true)) return blocked();
    const [left] = split(next[s.start]!, s.from),
      [, right] = split(next[s.end]!, s.to);
    const before = !!left.text || !right.text;
    const sequence = [
      ...(before ? [left] : []),
      ...items,
      ...(right.text
        ? [before ? right : { ...right, source: next[s.start]!.source, paper: left.paper, section: left.section }]
        : []),
    ];
    if (!before) {
      delete sequence.at(-1)!.paper;
      delete sequence.at(-1)!.section;
    }
    next.splice(i, s.end - i + 1, ...sequence);
    if (before) i++;
  }
  change(next);
  focus(i);
}
function object(block: Block) {
  insertItems([block]);
}
function contents() {
  const headings = blocks.value.filter((b) => b.heading && b.text.trim() && !b.hidden);
  if (!headings.length) {
    message.value = 'Apply a heading style to add entries to the contents list.';
    return;
  }
  insertItems([
    { locked: false, text: 'Contents', format: { bold: true, size: 16 } },
    ...headings.map((b) => ({ text: '  '.repeat((b.heading ?? 1) - 1) + b.text, locked: false })),
  ]);
  message.value = 'Inserted a list of the current headings. It stays as text when headings change.';
}
const adding = ref<'Link' | 'Footnote'>(),
  annotation = ref('');
function openAnnotation(kind: 'Link' | 'Footnote') {
  const s = activeRange();
  const b = blocks.value[s.start];
  if (!b || s.start !== s.end || s.from === s.to) {
    message.value = 'Select words in one paragraph first.';
    return;
  }
  const piece = pieceAt(b, s.from);
  annotation.value = (kind === 'Link' ? piece.link : piece.footnote) ?? '';
  adding.value = kind;
}
const validAnnotation = computed(() => adding.value !== 'Link' || !annotation.value || allowedLink(annotation.value.trim()));
function annotate() {
  if (!validAnnotation.value) return;
  const value = annotation.value.trim() || undefined;
  mark(adding.value === 'Link' ? { link: value } : { footnote: value });
  adding.value = undefined;
}
function clipboard(e: ClipboardEvent) {
  const s = current();
  if (s.start === s.end || !e.clipboardData || !valid(blocks.value, s)) return;
  e.preventDefault();
  const data = blocks.value
    .slice(s.start, s.end + 1)
    .map((b, j) => b.text.slice(j === 0 ? s.from : 0, s.start + j === s.end ? s.to : undefined))
    .join('\n');
  e.clipboardData.setData('text/plain', data);
  if (e.type === 'cut') {
    const next = cut(blocks.value, s);
    if (!next || draft.value.trim()) return blocked();
    change(next);
    focus(s.start, s.from);
  }
}
function paste(e: ClipboardEvent) {
  e.preventDefault();
  const text = e.clipboardData?.getData('text/plain');
  if (!text || busy.value || !paragraph(selected.value)) return;
  if (current().start === current().end) capture(e);
  const s = current(),
    items = pasteBlocks(text, e.clipboardData?.getData('text/html'));
  if (!items.length) {
    message.value = 'Paste a smaller selection.';
    return;
  }
  if (items[0]!.table) {
    insertItems(items);
    return;
  }
  if (s.start === s.end && items.length === 1) {
    const b = selected.value!;
    const inserted = items[0]!.text;
    const next = pasteAt(b, s.from, s.to, items[0]!);
    replace(s.start, track(b, next, mode.value === 'suggest', settings.author));
    focus(s.start, s.from + inserted.length);
    return;
  }
  const next = cut(blocks.value, s);
  if (!next) return blocked();
  const [left, right] = split(next[s.start]!, s.from);
  items[0] = merge(left, items[0]!);
  const end = items.at(-1)!.text.length;
  items[items.length - 1] = merge(items.at(-1)!, right);
  next.splice(s.start, 1, ...items);
  change(next);
  focus(s.start + items.length - 1, end);
}
function insertTable() {
  object(tableBlock({ header: true, rows: Array.from({ length: 3 }, () => ['', '', '']) }));
}
async function insertPicture() {
  if (!ready.value || draft.value.trim()) return;
  busy.value = true;
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['image'], only: ['png', 'jpg', 'jpeg', 'jfif'] });
    if (!file || !alive) return;
    const picture = (await call('runTool', { kind: 'words.picture', handles: [file.handle], params: {} })) as Picture;
    if (!alive) return;
    busy.value = false;
    object({ text: '', locked: false, picture });
    message.value = 'Added a reduced PNG without camera metadata. The original picture is unchanged.';
  } catch (e) {
    error(e);
  } finally {
    busy.value = false;
  }
}
function toggle(key: 'bold' | 'italic' | 'underline') {
  const b = selected.value;
  if (!paragraph(b)) return;
  mark({ [key]: !activeFormat.value?.format?.[key] });
}
function showPages(on: boolean) {
  pages.value = on;
  if (on) panel.value = false;
}
function find() {
  rail.value = true;
  void nextTick(() => shell.value?.querySelector<HTMLInputElement>('input[type=search]')?.focus());
}
const replaceCount = computed(() =>
  query.value ? blocks.value.reduce((sum, b) => sum + (paragraph(b) ? b.text.split(query.value).length - 1 : 0), 0) : 0,
);
function replaceAll() {
  if (!query.value || !replaceCount.value) return;
  const q = query.value;
  confirmation.value = false;
  const encoder = new TextEncoder();
  const total = blocks.value.reduce((sum, b) => sum + encoder.encode(b.text).length, 0);
  if (total + replaceCount.value * (encoder.encode(replacement.value).length - encoder.encode(q).length) > 2 << 20) {
    message.value = 'This replacement would make the document too large. Try a shorter replacement.';
    return;
  }
  change(blocks.value.map((b) => replaceMatches(b, q, replacement.value, mode.value === 'suggest', settings.author)));
}
function tableFocus(i: number) {
  if (!draft.value.trim()) index.value = i;
}
function resolveSome(accept: boolean, i?: number) {
  change(blocks.value.map((b, n) => (b.before !== undefined && (i === undefined || i === n) ? resolve(b, accept) : b)));
}
function addComment() {
  const b = selected.value;
  if (!b || b.locked || !draft.value.trim()) return;
  replace(index.value, {
    ...b,
    author: b.author ?? settings.author,
    date: b.date ?? new Date().toISOString(),
    comment: (b.comment ? b.comment + '\nReply — ' : '') + draft.value.trim(),
  });
  draft.value = '';
}
function done(i: number) {
  const b = { ...blocks.value[i]! };
  delete b.comment;
  if (b.before === undefined) {
    delete b.date;
    delete b.author;
  }
  replace(i, b);
}
async function older() {
  if (!ready.value) return;
  busy.value = true;
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['document'], only: ['docx'] });
    if (!file || !alive) return;
    if (!/\.docx$/i.test(file.name)) {
      message.value = 'Choose an earlier DOCX file.';
      return;
    }
    const doc = await read(file);
    if (!alive) return;
    const next = compare(blocks.value, doc.blocks, settings.author);
    if (!next) {
      message.value =
        'Compare needs matching paragraphs. Existing suggestions and protected content must match the earlier version.';
      return;
    }
    if (!next.some((b, i) => b !== blocks.value[i])) {
      message.value = 'No new differences in matching paragraphs. Existing suggestions are unchanged.';
      return;
    }
    busy.value = false;
    change(next);
    panel.value = true;
    message.value =
      'Compared paragraph text with ' +
      file.name +
      '. Refuse a new suggestion to restore its earlier wording. Formatting and objects were not compared.';
  } catch (e) {
    error(e);
  } finally {
    busy.value = false;
  }
}
async function save(format = 'docx'): Promise<boolean> {
  if (!ready.value) return false;
  if (draft.value.trim()) {
    panel.value = true;
    message.value = 'Add or clear the comment before saving.';
    return false;
  }
  busy.value = true;
  message.value = '';
  try {
    const choice = await call('pickSave', {
      name: title.value.replace(/\.docx$/i, '') + (props.file ? ' (edited)' : '') + '.' + format,
    });
    if (!choice || !alive) return false;
    const snapshot = blocks.value;
    const result = (await call('runTool', {
      kind: 'words.save',
      saveGrant: choice.grant,
      handles: props.file ? [props.file.handle] : [],
      params: { revision: loaded.value!.revision, comments: loaded.value!.comments, blocks: snapshot, format },
    })) as { warnings: Warning[] };
    if (format === 'docx') {
      discard();
      saved.value = snapshot;
      savedOnce.value = true;
    }
    message.value =
      (format === 'docx'
        ? 'Word copy saved.'
        : 'Exported ' + format.toUpperCase() + ' with proposed wording. Save a Word copy to keep review marks.') +
      ' ' +
      (result.warnings ?? []).map((w) => note(w)).join(' ');
    return format === 'docx' && !dirty.value;
  } catch (e) {
    error(e);
    return false;
  } finally {
    busy.value = false;
  }
}
const oldGuard = unsaved.get(props.id),
  oldSaver = savers.get(props.id);
const guard = () => dirty.value,
  saveCopy = () => save();
unsaved.set(props.id, guard);
savers.set(props.id, saveCopy);
onBeforeUnmount(() => {
  alive = false;
  if (unsaved.get(props.id) === guard) {
    if (oldGuard) unsaved.set(props.id, oldGuard);
    else unsaved.delete(props.id);
  }
  if (savers.get(props.id) === saveCopy) {
    if (oldSaver) savers.set(props.id, oldSaver);
    else savers.delete(props.id);
  }
});
function close() {
  if (!busy.value) {
    if (dirty.value) leave.value = true;
    else emit('close');
  }
}
async function saveAndExit() {
  if (await save()) emit('close');
  else leave.value = false;
}
useShortcuts({
  save: saveCopy,
  'save-as': saveCopy,
  undo: () => undo(),
  redo: () => undo(true),
  find,
  print: () => {
    message.value = 'Save as PDF to check the print layout before printing.';
  },
});
function keys(e: KeyboardEvent) {
  if (e.isComposing || busy.value || !(e.target instanceof HTMLElement)) return;
  const cmd = e.ctrlKey || e.metaKey,
    key = e.key.toLowerCase();
  const stop = () => {
    e.preventDefault();
    e.stopPropagation();
  };
  if (cmd && (key === 'z' || key === 'y') && e.target.closest('[data-at]')) {
    stop();
    undo(e.shiftKey || key === 'y');
    return;
  }
  if (!e.target.hasAttribute('data-at') || !paragraph(selected.value) || !e.target.matches('textarea,[contenteditable=true]'))
    return;
  if (!span.value || span.value.start === span.value.end) capture(e);
  const s = current(),
    b = selected.value,
    multi = s.start !== s.end;
  if (cmd && ['b', 'i', 'u'].includes(key)) {
    stop();
    toggle(key === 'b' ? 'bold' : key === 'i' ? 'italic' : 'underline');
    return;
  }
  if (cmd && key === 'k') {
    stop();
    openAnnotation('Link');
    return;
  }
  if (cmd && key === 'a' && s.from === 0 && s.to === b.text.length) {
    stop();
    let start = index.value,
      end = start;
    while (start > 0 && paragraph(blocks.value[start - 1])) start--;
    while (paragraph(blocks.value[end + 1])) end++;
    span.value = { start, end, from: 0, to: blocks.value[end]!.text.length };
    return;
  }
  if (e.shiftKey && (key === 'arrowdown' || key === 'arrowup')) {
    const i = key === 'arrowdown' ? s.end + 1 : s.start - 1;
    if (paragraph(blocks.value[i])) {
      stop();
      extend(i);
    }
    return;
  }
  if (key === 'tab' && b.list) {
    stop();
    listStyle(e.shiftKey ? 'less' : 'deeper');
    return;
  }
  if (multi && key === 'escape') {
    stop();
    focus(index.value);
    return;
  }
  if (multi && !cmd && (key === 'backspace' || key === 'delete' || key === 'enter' || e.key.length === 1)) {
    stop();
    const next = cut(blocks.value, s);
    if (!next) return blocked();
    const added = e.key.length === 1 ? e.key : '';
    if (key === 'enter') next.splice(s.start, 1, ...split(next[s.start]!, s.from));
    else if (added) next[s.start] = spliceText(next[s.start]!, s.from, s.from, added);
    change(next);
    focus(key === 'enter' ? s.start + 1 : s.start, key === 'enter' ? 0 : s.from + added.length);
    return;
  }
  if (key === 'enter' && e.shiftKey && b.runs) {
    stop();
    replace(s.start, spliceText(b, s.from, s.to, '\n'));
    focus(s.start, s.from + 1);
    return;
  }
  if (key === 'enter' && !e.shiftKey) {
    stop();
    if (b.list && !b.text) {
      listStyle('less');
      return;
    }
    const next = cut(blocks.value, s);
    if (!next || draft.value.trim()) return blocked();
    const halves = split(next[s.start]!, s.from);
    if (!halves[1].text && b.heading) {
      delete halves[1].heading;
      delete halves[1].format;
    }
    next.splice(s.start, 1, ...halves);
    change(next);
    focus(s.start + 1, 0);
    return;
  }
  if ((key === 'home' || key === 'end') && !cmd && !e.shiftKey) {
    stop();
    focus(index.value, key === 'home' ? 0 : b.text.length);
    return;
  }
  if (s.from !== s.to || e.shiftKey) return;
  const backwards = (key === 'backspace' || key === 'arrowleft') && s.from === 0;
  const forwards = (key === 'delete' || key === 'arrowright') && s.from === b.text.length;
  if (!backwards && !forwards) return;
  const neighbour = backwards ? s.start - 1 : s.start + 1;
  if (!paragraph(blocks.value[neighbour])) return;
  stop();
  if (key.startsWith('arrow')) {
    focus(neighbour, backwards ? undefined : 0);
    return;
  }
  const first = Math.min(s.start, neighbour),
    length = blocks.value[first]!.text.length;
  const next = cut(blocks.value, { start: first, end: first + 1, from: length, to: 0 });
  if (!next || draft.value.trim()) return blocked();
  change(next);
  focus(first, length);
}
const formatting = computed<Formatting | undefined>(() =>
  activeFormat.value ? { block: activeFormat.value, disabled: !canFormat.value, apply: mark, change: format } : undefined,
);
const canInsert = computed(() => ready.value && !draft.value.trim());
const canSetPaper = computed(() => !props.file || !!loaded.value?.setup);
const canWriteLetters = computed(() => canInsert.value && blocks.value.some(paragraph));
const menus = computed<Record<string, MenuEntry[]>>(() => {
  const list = (kind: Parameters<typeof listStyle>[0], label: string, icon: MenuEntry['icon']): MenuEntry => ({
    label,
    icon,
    disabled: !canFormat.value,
    ...(kind === 'bullet' || kind === 'number' ? { checked: selected.value?.list?.kind === kind } : {}),
    run: () => listStyle(kind),
  });
  const f = formatting.value;
  return {
    File: [
      { label: 'Save a Word copy', icon: 'save', keys: keyLabel('Mod+S'), run: saveCopy, disabled: !ready.value },
      {
        label: 'Export',
        icon: 'extract',
        disabled: !ready.value,
        items: (['pdf', 'html', 'md', 'txt'] as const).map((format) => ({
          label: 'Export ' + (format === 'md' ? 'Markdown' : format.toUpperCase()),
          icon: 'doc' as const,
          run: () => void save(format),
          disabled: !ready.value,
        })),
      },
      ...(canSetPaper.value
        ? [
            {
              label: 'Page setup',
              icon: 'settings' as const,
              divide: true,
              run: () => (settingPaper.value = true),
              disabled: !ready.value,
            },
          ]
        : []),
      {
        label: 'Return to ' + (props.file ? 'preview' : 'documents'),
        icon: 'left',
        divide: true,
        run: close,
        disabled: busy.value,
      },
    ],
    Edit: [
      { label: 'Undo', icon: 'undo', keys: keyLabel('Mod+Z'), run: () => undo(), disabled: busy.value || !back.value.length },
      {
        label: 'Redo',
        icon: 'redo',
        keys: keyLabel('Mod+Shift+Z'),
        run: () => undo(true),
        disabled: busy.value || !forward.value.length,
      },
      { label: 'Find and replace', icon: 'search', keys: keyLabel('Mod+F'), divide: true, run: find },
    ],
    View: [
      { label: 'Outline', icon: 'sidebar', checked: rail.value, run: () => (rail.value = !rail.value) },
      { label: 'Show pages', icon: 'book', checked: pages.value, run: () => showPages(!pages.value), disabled: !ready.value },
      { label: 'Review', icon: 'note', checked: panel.value && !pages.value, run: toggleReview },
    ],
    Insert: [
      { label: 'Insert picture', icon: 'image', run: insertPicture, disabled: !canInsert.value },
      { label: 'Insert table', icon: 'table', run: insertTable, disabled: !canInsert.value },
      {
        label: 'Link',
        icon: 'link',
        keys: keyLabel('Mod+K'),
        run: () => openAnnotation('Link'),
        disabled: !canFormat.value,
      },
      { label: 'Footnote', icon: 'note', run: () => openAnnotation('Footnote'), disabled: !canFormat.value },
      { label: 'Contents list', icon: 'numbers', run: contents, disabled: !canInsert.value },
      {
        label: 'Page break before',
        icon: 'page-break',
        divide: true,
        checked: !!f?.block.format?.pageBreak,
        run: () => mark({ pageBreak: !selected.value?.format?.pageBreak }),
        disabled: !canFormat.value,
      },
      { label: 'Add paragraph', icon: 'plus', run: append, disabled: !ready.value },
    ],
    Format: f
      ? [
          { label: 'Text', icon: 'bold', items: textItems(f) },
          { label: 'Highlight', icon: 'highlight', items: highlightItems(f) },
          { label: 'Paragraph style', icon: 'text', items: styleItems(f) },
          { label: 'Alignment', icon: 'align-left', items: alignItems(f) },
          { label: 'Line spacing', icon: 'line-space', items: spacingItems(f) },
          {
            label: 'Lists',
            icon: 'bullets',
            items: [
              list('bullet', 'Bulleted list', 'bullets'),
              list('number', 'Numbered list', 'numbers'),
              { ...list('deeper', 'Increase list level', 'indent-more'), divide: true },
              list('less', 'Decrease list level', 'indent-less'),
            ],
          },
          {
            label: 'Copy formatting',
            icon: 'roller',
            divide: true,
            run: () => (copied.value = { ...activeFormat.value?.format }),
            disabled: f.disabled,
          },
          {
            label: 'Paste formatting',
            icon: 'paste',
            run: () => mark({ ...copied.value }),
            disabled: !copied.value || f.disabled,
          },
          {
            label: 'Clear formatting',
            icon: 'clear-format',
            run: () => format({ ...f.block, format: undefined }),
            disabled: f.disabled,
          },
        ]
      : [],
    Tools: [
      { label: 'Letters from a list', icon: 'copy', run: () => (letters.value = true), disabled: !canWriteLetters.value },
      { label: 'Compare with earlier DOCX', icon: 'compare', run: older, disabled: !ready.value },
      {
        label: 'Suggest changes while writing',
        icon: 'pen',
        divide: true,
        checked: mode.value === 'suggest',
        run: () => (mode.value = mode.value === 'suggest' ? 'edit' : 'suggest'),
      },
      { label: 'Accept all', icon: 'check', run: () => resolveSome(true), disabled: !pending.value || busy.value },
      { label: 'Refuse all', icon: 'close', run: () => resolveSome(false), disabled: !pending.value || busy.value },
    ],
  };
});
function toggleReview() {
  panel.value = pages.value || !panel.value;
  pages.value = false;
}
</script>
<template>
  <section ref="shell" class="writer" data-studio="document" aria-label="Word copy" @keydown="keys">
    <StudioHeader kind="document" :name="title" :state="status" :menus="menus">
      <template #actions>
        <button class="btn" :disabled="!ready" @click="save('pdf')"><AppIcon name="doc" :size="17" />Save as PDF</button>
        <button class="btn primary" :disabled="!ready" @click="save()"><AppIcon name="save" :size="17" />Save copy</button>
      </template>
      <template #toolbar>
        <ToolRow>
          <ToolGroup :line="false">
            <ToolButton name="Outline" icon="sidebar" :on="rail" @click="rail = !rail" />
            <ToolButton name="Undo" icon="undo" combo="Mod+Z" :disabled="busy || !back.length" @click="undo()" />
            <ToolButton name="Redo" icon="redo" combo="Mod+Shift+Z" :disabled="busy || !forward.length" @click="undo(true)" />
          </ToolGroup>
          <WordFormat v-if="activeFormat" :block="activeFormat" :disabled="!canFormat" @change="format" @apply="mark" />
          <ToolGroup :rank="2" :line="false">
            <ToolButton
              name="Bulleted list"
              hint="Bulleted list · Tab to nest"
              icon="bullets"
              :on="selected?.list?.kind === 'bullet'"
              :disabled="!canFormat"
              @click="listStyle('bullet')"
            />
            <ToolButton
              name="Numbered list"
              hint="Numbered list · Tab to nest"
              icon="numbers"
              :on="selected?.list?.kind === 'number'"
              :disabled="!canFormat"
              @click="listStyle('number')"
            />
          </ToolGroup>
          <ToolGroup :rank="3">
            <ToolButton name="Insert link" icon="link" combo="Mod+K" :disabled="!canFormat" @click="openAnnotation('Link')" />
            <ToolButton
              name="Insert picture"
              hint="Insert a reduced PNG or JPEG copy without camera metadata"
              icon="image"
              :disabled="!canInsert"
              @click="insertPicture"
            />
            <ToolButton
              name="Insert table"
              hint="Insert table at the cursor"
              icon="table"
              :disabled="!canInsert"
              @click="insertTable"
            />
          </ToolGroup>
          <div class="grow" />
          <ToolGroup :line="false">
            <ToolButton name="Find and replace" icon="search" combo="Mod+F" @click="find" />
            <ToolButton
              name="Show pages"
              hint="Preview the current PDF layout"
              icon="book"
              :on="pages"
              :disabled="!ready"
              @click="showPages(!pages)"
            />
            <select v-model="mode" aria-label="Writing mode">
              <option value="edit">Editing</option>
              <option value="suggest">Suggesting</option>
            </select>
            <button class="btn quiet" title="Changes and comments" :aria-pressed="panel && !pages" @click="toggleReview">
              <AppIcon name="note" :size="18" />Review ({{ changes.length + (loaded?.notes?.length ?? 0) }})
            </button>
          </ToolGroup>
        </ToolRow>
      </template>
    </StudioHeader>
    <div v-if="issue" class="status" role="status">{{ issue }}</div>
    <div v-if="message" class="status" role="status">{{ message }}</div>
    <div v-if="loaded?.blocks.some((b) => b.hidden)" class="status">
      Hidden text stays in the Word copy. Letters omit paragraphs with hidden text.
    </div>
    <div class="desk">
      <aside v-if="rail" class="outline scroll">
        <h2>Outline</h2>
        <input v-model.trim="query" type="search" class="input" placeholder="Find text" aria-label="Find text" />
        <template v-if="query"
          ><input v-model="replacement" type="text" aria-label="Replace with" class="input" placeholder="Replace with" /><button
            class="btn"
            :disabled="!replaceCount || !ready"
            @click="confirmation = true"
          >
            Replace all ({{ replaceCount }})</button
          ><small>Exact case · Editable text</small></template
        >
        <button v-for="{ block, i } of list" :key="i" class="entry clip" :aria-current="index === i" @click="focus(i)">
          {{ block.text.slice(0, 80) || 'Paragraph ' + (i + 1) }}
        </button>
        <span v-if="!list.length && query" class="muted">No matches.</span>
      </aside>
      <div ref="canvas" class="canvas scroll">
        <article ref="page" class="paper-sheet" :style="[paperStyle, { zoom: zoom / 100 }]" @copy="clipboard" @cut="clipboard">
          <header v-if="currentSetup?.header" class="paper-header" aria-label="Document header">{{ currentSetup.header }}</header>
          <p v-if="!loaded" class="paper-status">
            {{ busy ? 'Opening the copy…' : 'Return to the preview to read this document.' }}
          </p>
          <div
            v-for="(b, i) of blocks"
            :key="i"
            class="block"
            :class="{
              heading: b.heading,
              'heading-fallback': b.heading && !paraLookOf(b).sizePt && !b.format?.size,
              proposed: b.before !== undefined,
              multiselected: span && span.start !== span.end && i >= span.start && i <= span.end,
            }"
            :style="b.table || b.picture ? undefined : blockStyle(b, paraLookOf(b))"
          >
            <span v-if="b.list" class="marker">{{ bullet[i] }}</span>
            <div v-if="b.format?.pageBreak" class="break"><span>Page break</span></div>
            <WordTable
              v-if="b.table"
              :name="'Table ' + (i + 1)"
              :grid="b.table"
              :locked="b.locked"
              :table-look="blockLookOf(b)?.table"
              :normal="normalLook"
              :data-at="i"
              :disabled="busy || !!draft.trim()"
              @select="tableFocus(i)"
              @change="(next) => replace(i, next)"
            />
            <WordPicture
              v-else-if="b.picture"
              :picture="b.picture"
              :data-at="i"
              :disabled="busy"
              @change="(picture) => replace(i, { ...b, picture })"
            />
            <div v-else-if="b.locked" tabindex="0" :data-at="i" class="locked">
              <small>{{
                b.before !== undefined
                  ? 'Tracked paragraph · Accept or refuse in Review'
                  : loaded?.blocks[b.source ?? i]?.before !== undefined
                    ? 'Resolved · Read only'
                    : 'Kept as it is'
              }}</small>
              <div :style="display(b, paraLookOf(b))">{{ b.text }}</div>
            </div>
            <textarea
              v-else-if="index === i && !b.runs?.length"
              :data-at="i"
              :disabled="busy"
              :value="b.text"
              :style="display(b, paraLookOf(b))"
              dir="auto"
              spellcheck="true"
              :rows="
                Math.min(
                  22,
                  b.text.split('\n').reduce((n, s) => n + Math.max(1, Math.ceil(s.length / 62)), 0),
                )
              "
              :aria-label="'Paragraph ' + (i + 1)"
              placeholder="Write here…"
              @input="
                input(($event.target as HTMLTextAreaElement).value);
                capture($event);
              "
              @focus="capture"
              @mouseup="capture"
              @select="capture"
              @keyup="(!span || span.start === span.end) && capture($event)"
              @paste="paste"
            />
            <WordLine
              v-else
              :index="i"
              :block="b"
              :block-look="blockLookOf(b)"
              :normal="normalLook"
              :active="index === i"
              :disabled="busy"
              @type="input"
              @range="
                (s) => {
                  if (!span || span.start === span.end) span = s;
                }
              "
              @choose="choose(i, $event)"
              @paste="paste"
            />
            <small v-for="(r, j) of b.runs?.filter((r) => !!r.footnote)" :key="j" class="footnote">* {{ r.footnote }}</small>
          </div>
          <div v-if="currentSetup?.footer || currentSetup?.numbers" class="paper-footer" aria-label="Document footer">
            <span>{{ currentSetup?.footer }}</span>
            <span v-if="currentSetup?.numbers" class="paper-page-num">1</span>
          </div>
        </article>
      </div>
      <WordPages
        v-if="pages && loaded"
        :blocks="blocks"
        :file="file"
        :comments="loaded.comments"
        :revision="loaded.revision"
        @close="showPages(false)"
      />
      <aside v-if="panel && !pages" class="review scroll">
        <h2>
          Review <small>{{ pending }} pending</small>
        </h2>
        <p class="muted">
          Review one paragraph at a time. Word keeps suggestions and comments. PDF and text use proposed wording.
        </p>
        <p v-if="loaded?.blocks.some((b) => b.before !== undefined)" class="muted">
          Accept or refuse imported text changes by paragraph. More complex changes stay in the original parts.
        </p>
        <template v-if="loaded?.comments && paragraph(selected)">
          <label class="sr" for="word-comment">Paragraph {{ index + 1 }}</label>
          <textarea
            id="word-comment"
            v-model="draft"
            class="input"
            rows="2"
            maxlength="4000"
            aria-label="Comment"
            :disabled="busy"
            :placeholder="'Comment on paragraph ' + (index + 1) + '…'"
          />
          <button class="btn" :disabled="busy || !draft.trim()" @click="addComment">
            {{ selected.comment ? 'Reply' : 'Add comment' }}
          </button>
        </template>
        <p v-else-if="loaded && !loaded.comments" class="muted">Imported comments are read-only. Add new comments in Word.</p>
        <div v-if="pending > 1" class="row">
          <button class="btn" :disabled="busy" @click="resolveSome(true)">Accept all</button
          ><button class="btn" :disabled="busy" @click="resolveSome(false)">Refuse all</button>
        </div>
        <section
          v-for="{ block: b, i } of changes"
          :key="i"
          class="card"
          :class="{ suggestion: b.before !== undefined && !b.comment, active: i === index }"
        >
          <button class="card-title" @click="focus(i)" :title="'Go to paragraph ' + (i + 1)">
            <span class="badge" aria-hidden="true">{{ initials(b.author) }}</span><span class="clip">{{
              b.author || 'Reviewer'
            }}</span>
            <span class="sr"> · Paragraph {{ i + 1 }}</span>
            <small v-if="b.date" :title="new Date(b.date).toLocaleString()">{{ moment(b.date) }}</small>
          </button>
          <template v-if="b.before !== undefined"
            ><del>{{ b.before }}</del
            ><ins>{{ b.text }}</ins>
            <div class="row">
              <button class="decision yes" :disabled="busy" @click="resolveSome(true, i)">Accept</button
              ><button class="decision no" :disabled="busy" @click="resolveSome(false, i)">Refuse</button>
            </div></template
          >
          <template v-if="b.comment"
            ><p>{{ b.comment }}</p>
            <button class="decision" :disabled="busy" @click="done(i)">Remove comment</button></template
          >
        </section>
        <section v-for="(note, n) of loaded?.notes" :key="'note' + n" class="card">
          <button v-if="note.index !== null" class="card-title" @click="focus(note.index)">
            <span class="badge" aria-hidden="true">{{ initials(note.author) }}</span><span class="clip">{{
              note.author || 'Reviewer'
            }}</span
            ><span class="sr"> · Paragraph {{ note.index + 1 }}</span>
            <small v-if="note.date" :title="new Date(note.date).toLocaleString()">{{ moment(note.date) }}</small>
          </button>
          <strong v-else>{{ note.author || 'Reviewer' }}</strong>

          <p>{{ note.text }}</p>
        </section>
      </aside>
    </div>
    <StatusBar v-model:zoom="zoom" :fit="fitWidth">
      <span>{{ words.toLocaleString() }} {{ words === 1 ? 'word' : 'words' }}</span>
      <span>{{ paragraphs.toLocaleString() }} {{ paragraphs === 1 ? 'paragraph' : 'paragraphs' }}</span>
    </StatusBar>
    <ModalDialog v-if="available && loaded" title="Recover unsaved changes?" @close="resume">
      <p>An earlier editing session left a copy on this computer. The original stays unchanged.</p>
      <div class="row">
        <button class="btn" @click="discard">Discard changes</button
        ><button class="btn primary" @click="resume">Recover changes</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="adding" :title="adding" @close="adding = undefined">
      <form class="annotation" @submit.prevent="annotate">
        <label
          >{{ adding === 'Link' ? 'Web or email address' : 'Footnote text'
          }}<input
            class="input"
            v-model="annotation"
            :maxlength="adding === 'Link' ? 2048 : 800"
            :placeholder="adding === 'Link' ? 'https://…' : 'Write a note'"
        /></label>
        <p v-if="!validAnnotation">Use https://, http:// or mailto: without sign-in details.</p>
        <p v-else-if="adding === 'Link'">The address is saved in the copy. Nothing is opened.</p>
        <div class="row">
          <button type="button" class="btn" @click="adding = undefined">Cancel</button
          ><button type="submit" class="btn primary" :disabled="!validAnnotation">
            {{ annotation.trim() ? 'Apply' : 'Remove' }}
          </button>
        </div>
      </form>
    </ModalDialog>
    <ModalDialog v-if="confirmation" title="Replace matching text?" @close="confirmation = false"
      ><p>
        Change {{ replaceCount }} occurrences of “{{ query }}” in editable paragraphs.
        {{ replacement ? 'Use “' + replacement + '” instead.' : 'Remove the matching text.' }}
      </p>
      <div class="row">
        <button class="btn" @click="confirmation = false">Cancel</button
        ><button class="btn primary" @click="replaceAll">Replace</button>
      </div></ModalDialog
    >
    <WordPaper
      v-if="settingPaper && blocks[0]"
      :paper="blocks[0].section ?? blocks[0].paper ?? loaded?.setup"
      @close="settingPaper = false"
      @apply="
        (paper) => {
          replace(0, { ...blocks[0]!, ...(file ? { section: paper } : { paper }) });
          settingPaper = false;
          message = 'Page setup applied. Check the layout with Show pages.';
        }
      "
    />
    <Letters
      :initial="props.input?.lettersFrom"
      v-if="letters && loaded"
      :blocks="blocks"
      :index="index"
      :revision="loaded.revision"
      :file="file"
      @change="(i, text) => replace(i, edit(blocks[i]!, text, false))"
      @close="letters = false"
    />
    <ModalDialog v-if="leave" title="Save your Word copy?" @close="leave = false"
      ><p>Leaving discards unsaved changes. Your original stays unchanged.</p>
      <div class="row">
        <button class="btn" :disabled="busy" @click="leave = false">Keep editing</button
        ><button
          class="btn"
          :disabled="busy"
          @click="
            discard();
            emit('close');
          "
        >
          Discard</button
        ><button class="btn primary" :disabled="busy" @click="saveAndExit">Save copy</button>
      </div></ModalDialog
    >
  </section>
</template>
<style scoped>
.writer {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  container-type: inline-size;
  background: var(--panel);
  --blue: #2456b8;
  --green: #116b48;
  --red: #a63843;
}
textarea {
  resize: none;
}
[data-theme='dark'] .writer {
  --blue: #a5c1ff;
  --green: #86dbac;
  --red: #ffacb4;
}
[data-theme='contrast'] .writer {
  --blue: var(--ink);
  --green: var(--ink);
  --red: var(--ink);
}
.desk {
  display: flex;
  min-height: 0;
  flex: 1;
  position: relative;
}
aside {
  padding: 16px;
  flex: none;
  width: 176px;
  overflow: auto;
  background: var(--panel);
}
h2 {
  font-size: 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 6px 9px;
  border-radius: 7px;
  background: var(--sunken);
  margin: 0 0 9px;
}
small {
  font-size: 12px;
  color: var(--muted);
  font-weight: 400;
  display: block;
}
.entry {
  display: block;
  width: 100%;
  border-radius: 7px;
  color: var(--ink);
  text-align: left;
  background: none;
  border: 0;
  padding: 8px 10px;
  max-width: 100%;
  font-weight: 600;
}
.entry[aria-current='true'] {
  color: var(--blue);
  background: color-mix(in srgb, var(--blue) 12%, var(--panel));
}
.review {
  position: relative;
  width: 286px;
  font-size: 13px;
  border-left: 1px solid var(--line);
}
.outline {
  border-right: 1px solid var(--line);
  padding-inline: 10px;
  background: color-mix(in srgb, var(--sunken) 25%, var(--panel));
}
.canvas {
  background: var(--stage);
  flex: 1;
  min-width: 0;
  overflow: auto;
  padding: 24px;
}
article.paper-sheet {
  position: relative;
  display: flex;
  flex-direction: column;
  min-height: 100%;
  margin: auto;
  box-sizing: border-box;
  background: #ffffff;
  color: #1a1d24;
  color-scheme: light;
  border: 1px solid #d5dce3;
  box-shadow: 0 5px 20px rgb(21 40 33 / 12%);
  font:
    11pt/1.15 'Calibri',
    'Carlito',
    'Segoe UI',
    'Liberation Sans',
    var(--font);
}
[data-theme='contrast'] article.paper-sheet {
  border-color: #000000;
}
.paper-header,
.paper-footer {
  font-size: 9pt;
  color: #5c6675;
  overflow-wrap: anywhere;
}
.paper-header {
  border-bottom: 1px solid #e4e9ee;
  padding-bottom: 6pt;
  margin-bottom: 12pt;
}
.paper-footer {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12pt;
  margin-top: auto;
  padding-top: 12pt;
  border-top: 1px solid #e4e9ee;
}
.paper-page-num {
  margin-left: auto;
  font-variant-numeric: tabular-nums;
}
.paper-status {
  color: #5c6675;
}
.block {
  position: relative;
  margin-bottom: 8pt;
}
.marker {
  position: absolute;
  inset-inline-start: 0;
  top: 0;
  transform: translateX(-100%);
  padding: 2px 6px 0 0;
  font-variant-numeric: tabular-nums;
}
.footnote {
  padding: 4px 2px;
  color: #4a5568;
  border-top: 1px solid #d4dce3;
  overflow-wrap: anywhere;
}
.multiselected {
  background: rgb(5 99 193 / 14%);
}
.annotation .input {
  display: block;
  width: 100%;
  margin: 12px 0;
}
.heading-fallback {
  font-weight: 600;
  font-size: 16pt;
  line-height: 1.25;
  margin-top: 14pt;
}
.heading-fallback:first-child {
  font-size: 20pt;
  margin-top: 0;
  letter-spacing: -0.3px;
}
.para,
.block textarea,
.locked {
  font: inherit;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  display: block;
  width: 100%;
  text-align: left;
  background: none;
  color: inherit;
  padding: 2px 3px;
  border: 1px solid transparent;
}
.para:hover,
.para:focus,
.block textarea:focus {
  border-color: #cbd5e1;
  border-radius: 3px;
}
.block textarea {
  field-sizing: content;
  min-height: 1lh;
  max-height: 24lh;
  caret-color: #0563c1;
}
.proposed .para,
.proposed textarea,
.proposed .locked div {
  color: #116b48;
  text-decoration: underline;
  text-underline-offset: 0.25em;
}
.block textarea:focus-visible {
  outline: 2px solid #0563c1;
  outline-offset: 2px;
}

.locked {
  border: 1px dashed #cbd5e1;
  max-height: 230px;
  overflow: auto;
}
.locked small {
  color: #4a5568;
}
.card {
  margin-top: 12px;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-left: 3px solid var(--blue);
  border-radius: 8px;
  overflow-wrap: anywhere;
}
.card.active {
  background: color-mix(in srgb, var(--blue) 5%, var(--panel));
}
.card.suggestion {
  border-left-color: var(--green);
}
.card-title {
  display: flex;
  width: 100%;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  font-weight: 600;
  background: transparent;
  border: none;
  padding: 0;
  text-align: left;
  color: var(--ink);
}
.card-title small {
  margin-left: auto;
}
.badge {
  height: 23px;
  min-width: 23px;
  display: grid;
  place-items: center;
  background: var(--blue);
  color: var(--panel);
  font-weight: 600;
  font-size: 10px;
  border-radius: 50%;
}
.suggestion .badge {
  background: var(--green);
}
.decision {
  color: var(--blue);
  font-weight: 500;
  min-height: 26px;
  border: none;
  padding: 1px 5px;
  background: none;
  border-radius: 5px;
}
.decision:hover {
  background: var(--sunken);
  text-decoration: underline;
}
.decision.yes {
  color: var(--green);
}
.decision.no {
  color: var(--red);
}
.card p,
.card del,
.card ins {
  display: block;
  white-space: pre-wrap;
  margin: 8px 0;
}
.card del {
  color: var(--red);
}
.card ins {
  color: var(--green);
}
.review .input,
.outline .input {
  width: 100%;
  margin: 8px 0;
}
.review .row {
  flex-wrap: wrap;
  margin-top: 8px;
}
.status {
  padding: 8px 16px;
  font-size: 12px;
  border-top: 1px solid var(--line);
  color: var(--ink);
  max-height: 100px;
  overflow: auto;
}
@container (max-width:980px) {
  aside {
    width: 150px;
    padding: 12px;
  }
  .review {
    width: 245px;
  }
  .canvas {
    padding: 10px;
  }
}
@container (max-width:740px) {
  .desk {
    flex-wrap: wrap;
  }
  .outline,
  .review {
    width: 100%;
    max-height: 27%;
    padding: 8px;
  }
  .canvas {
    min-height: 40%;
    height: 46%;
  }
  .canvas:first-child,
  .canvas:last-child {
    height: 73%;
  }
  .canvas:only-child {
    height: 100%;
  }
}
.break {
  border-top: 1px dashed #94a3b8;
  font-size: 11px;
  color: #5c6675;
  margin: 14px 0;
}
</style>
