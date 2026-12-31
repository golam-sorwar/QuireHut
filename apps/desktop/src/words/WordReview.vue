<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Warning } from '@/bindings/Warning';
import { call, asError } from '@/lib/bridge';
import { explain, note } from '@/lib/format';
import { combo, modals, useShortcuts, useVisible } from '@/lib/shortcuts';
import { openFiles, refreshHistory, report, savers, unsaved, settings } from '@/lib/store';
import { decodeLink, type Place } from '@/notes/links/place';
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
  directToLook,
  fromInput,
  frame,
  fromRight,
  linkOf,
  mergeLook,
  pageStyle,
  paragraph,
  tableBlock,
  type Appearance,
  type Picture,
} from './layout';
import { clean } from './clean';
import { rowKeys } from './rows';
import WordBlock from './WordBlock.vue';
import PageFlow from './PageFlow.vue';
import PageRuler from './PageRuler.vue';
import { pageStack } from './stack';
import { GAP, px } from './sheets';
import { pageCount } from './pageCount';
import WordFormat from './WordFormat.vue';
import WordPages from './WordPages.vue';
import ParagraphSettings from './ParagraphSettings.vue';
import PageSetup from './PageSetup.vue';
import PageNumbers from './PageNumbers.vue';
import EdgeBand from './EdgeBand.vue';
import { modernBlocks, standardPaper } from './paper';
import { pagesOf } from './pagesOf';
import type { Part } from './edges';
import InsertMenu from '@/components/work/InsertMenu.vue';
import type { WorkAction } from '@/components/work/action';
import SendTo from '@/components/work/SendTo.vue';
import { plainText } from '@/lib/sendTo';
import { chosenWords } from './selection';
import SelectionBar from './SelectionBar.vue';
import { slashMenu } from './slash';
import { dragSelection } from './drag';
import { shade } from './shade';
import { useWordRecovery } from './recovery';
import { LOOKS, refill } from './older';
import { wordEditor } from './editor';
import { wordKeys } from './keys';
import { applyStyle, markers, note as runNote, pieceAt, portion, spliceText } from './runs';
import OutlinePanel from './OutlinePanel.vue';
import ReviewMargin from './ReviewMargin.vue';
import RepeatedField from './RepeatedField.vue';
import Bibliography from './Bibliography.vue';
import Captions from './Captions.vue';
import ShareCheck from './ShareCheck.vue';
import AboutDocument from './AboutDocument.vue';
import StyleSettings from './StyleSettings.vue';
import SymbolList from './SymbolList.vue';
import SavedTexts from './SavedTexts.vue';
import SavedCopy, { type CopyReport } from '@/components/SavedCopy.vue';
import { copyReport } from './copied';
import SpellingReview from './SpellingReview.vue';
import { wordMenus } from './menus';
import { allowedLink } from './clipboard';
import { compare, edit, resolve, track, type Block, type EdgeKind, type Look, type Review, type Tracked } from './review';

const props = defineProps<{ id: string; file?: OpenedFile; input?: WordInput }>();
const emit = defineEmits<{ close: []; refuse: [reason: string] }>();
const letters = ref(false),
  settingPaper = ref(false),
  settingParagraph = ref(false),
  numbering = ref(false);
const title = computed(
  () => props.file?.name ?? (props.input?.name ? props.input.name.replace(/\.docx$/i, '') + '.docx' : 'Untitled.docx'),
);
const pages = ref(false);
const preview = useTemplateRef<InstanceType<typeof WordPages>>('preview');
const leave = ref(false);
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
const canvas = ref<HTMLElement>(),
  page = ref<HTMLElement>();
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
/** The page at the middle of the window, from its upper to its lower edge. */
function fitPage() {
  const room = canvas.value?.clientHeight,
    p = allPages.value[pageNow.value];
  if (!room || !p) return;
  const high = px(papers.value[p.section]!.height);
  const rulerHeight = canvas.value?.querySelector<HTMLElement>('.over')?.offsetHeight ?? 0;
  zoom.value = Math.max(50, Math.min(widest() ?? 200, Math.floor(((room - rulerHeight - 16) * 100) / high)));
  void nextTick(() => stack.show(p, true));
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
const shell = ref<HTMLElement>();
const visible = useVisible();
const editor = wordEditor({
  // A delayed read must not place the caret in a pane that has since given up the keyboard.
  page: () => (visible.value && !modals.open ? page.value : undefined),
  review: () => {
    panel.value = true;
  },
  suggested: () => {
    if (!pages.value) panel.value = true;
  },
});
const { blocks, saved, loaded, index, span, message, busy, draft, mode, back, forward } = editor;
const { selected, ready, canFormat, activeFormat } = editor;
const { change, replace, undo, focus, append, activeRange, mark, format, listStyle, indent, clear } = editor;
const { insertItems, clipboard, looks, settle, pageBreak, untracked } = editor;
const keyOf = rowKeys(blocks);
const typeKeys = wordKeys(editor, () => openAnnotation('Link'));
const slash = slashMenu(editor, () => page.value),
  slashOpen = slash.open,
  slashQuery = slash.query,
  slashList = useTemplateRef<InstanceType<typeof InsertMenu>>('slashList');
/** The open "/" list has the first say, then a writer without distractions, then the paragraph. */
function keys(e: KeyboardEvent) {
  if (slashOpen.value && (e.key === 'Escape' || slashList.value?.key(e))) {
    if (e.key === 'Escape') slash.close();
    e.preventDefault();
    e.stopPropagation();
    return;
  }
  if (!edgeKeys(e)) typeKeys(e);
}
const quiet = ref(false);
/** The way back has to work wherever the keyboard is, also right after the menu closed. */
function leaveQuiet(e: KeyboardEvent) {
  if (e.key === 'Escape' && quiet.value && visible.value && !e.defaultPrevented && !modals.open) quiet.value = false;
}
onMounted(() => window.addEventListener('keydown', leaveQuiet));
onBeforeUnmount(() => window.removeEventListener('keydown', leaveQuiet));
watch(quiet, () => settle(), { flush: 'post' });
const drag = dragSelection(editor),
  several = computed(() => !!span.value && span.value.start !== span.value.end),
  exact = ref(false);
watch(
  [span, blocks],
  async () => {
    if (several.value) await nextTick();
    exact.value = shade(page.value, span.value);
  },
  { flush: 'post' },
);
const slashItems = computed<WorkAction[]>(() => {
  const style = (level: number, label: string): WorkAction => ({ label, icon: 'heading', run: () => format(level) });
  return [
    style(1, 'Heading 1'),
    style(2, 'Heading 2'),
    style(3, 'Heading 3'),
    { label: 'Normal text', icon: 'text', run: style(0, '').run },
    { label: 'Bulleted list', icon: 'bullets', run: () => listStyle('bullet') },
    { label: 'Numbered list', icon: 'numbers', run: () => listStyle('number') },
    { label: 'Table', icon: 'table', run: insertTable, disabled: !canInsert.value },
    { label: 'Picture', icon: 'image', run: () => void insertPicture(), disabled: !canInsert.value },
    { label: 'Page break', icon: 'page-break', run: pageBreak },
    { label: 'Contents list', icon: 'numbers', run: contents, disabled: !canInsert.value },
    { label: 'Date', icon: 'calendar', run: () => insertWords(new Date().toLocaleDateString([], { dateStyle: 'long' })) },
  ];
});
const symbol = ref(false),
  styles = ref(false),
  keeping = ref<'template' | 'text'>();
function insertWords(words: string) {
  const s = editor.current(),
    b = selected.value;
  if (!ready.value || !paragraph(b) || s.start !== s.end || openEdge.value) return;
  if (s.from !== s.to && portion(b, s.from, s.to).some(runNote)) {
    message.value = 'Choose text without a footnote or endnote first.';
    return;
  }
  replace(s.start, track(b, spliceText(b, s.from, s.to, words), mode.value === 'suggest', settings.author));
  focus(s.start, s.from + words.length);
}
async function startComment() {
  quiet.value = false;
  pages.value = false;
  panel.value = true;
  await nextTick();
  reviewMargin.value?.comment();
}
const counted = new WeakMap<Block, number>();
/** Counted once for each paragraph, so a long document costs no more per letter than a short one. */
function wordsIn(b: Block) {
  let n = counted.get(b);
  if (n === undefined) counted.set(b, (n = b.text.match(/\S+/gu)?.length ?? 0));
  return n;
}
const words = computed(() => blocks.value.reduce((sum, b) => sum + wordsIn(b), 0));
const paragraphs = computed(() => blocks.value.filter((b) => !b.table && !b.picture && !b.contents).length);
const details = ref(false);
const checking = ref(false);
const field = ref(false);
const bibliography = ref(false);
const caption = ref<'caption' | 'reference'>();
const characters = computed(() => {
  let count = 0;
  for (const b of blocks.value) for (const _ of b.text) count++;
  return count;
});
const comments = computed(() => blocks.value.filter((b) => b.comment).length + (loaded.value?.notes?.length ?? 0));
const dirty = computed(() => blocks.value !== saved.value || !!draft.value.trim());
const tableNotice = 'If a table was linked to a spreadsheet, recovery keeps the values only. The table won’t refresh.';
const { previous, issue, resume, discard } = useWordRecovery<{
  revision: string;
  blocks: Block[];
  draft: string;
  index: number;
  looks?: number;
}>(
  props,
  () =>
    loaded.value && dirty.value
      ? { revision: loaded.value.revision, blocks: blocks.value, draft: draft.value, index: index.value, looks: LOOKS }
      : null,
  (value) => {
    const file = value.revision === loaded.value?.revision ? loaded.value.blocks : undefined;
    const older = file && (value.looks === LOOKS ? value.blocks : refill(value.blocks, file, value.looks, loaded.value?.styles));
    const next = older && modernBlocks(older, loaded.value?.setup);
    if (!next?.length) {
      message.value = 'This file has changed. Its recovery copy cannot be applied safely.';
      return;
    }
    change(next);
    index.value = Math.max(0, Math.min(value.index, next.length - 1));
    draft.value = value.draft;
    message.value = 'Recovered your changes. Save a copy to keep them.' + (next.some((b) => b.table) ? ' ' + tableNotice : '');
    focus(index.value);
  },
);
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
/** The last Word copy that was saved here, and what should be in it. */
const lastCopy = shallowRef<{ grant: string; name: string; blocks: Block[] }>();
const inspecting = shallowRef<{ name: string; report?: CopyReport; problem?: string; file?: OpenedFile }>();
/** Reads the copy from the disk again. Nothing is written. */
async function inspect() {
  const copy = lastCopy.value;
  if (!copy || inspecting.value) return;
  const now: { name: string; report?: CopyReport; problem?: string; file?: OpenedFile } = { name: copy.name };
  inspecting.value = { ...now };
  try {
    now.file = (await call('runTool', {
      kind: 'words.draft',
      handles: [],
      params: { act: 'saved', grant: copy.grant },
    })) as OpenedFile;
    now.name = now.file.name;
    const doc = (await call('runTool', { kind: 'words.read', handles: [now.file.handle], params: {} })) as Review;
    now.report = copyReport(copy.blocks, doc, props.file ? loaded.value : undefined);
  } catch (e) {
    const problem = explain(asError(e));
    now.problem = problem.title + ' ' + problem.next;
  }
  if (alive && inspecting.value) inspecting.value = now;
  else dropCopy(now.file);
}
const dropCopy = (file?: OpenedFile) => file && void call('forget', { handles: [file.handle] }).catch(() => {});
function closeCopy() {
  dropCopy(inspecting.value?.file);
  inspecting.value = undefined;
}
function openCopy() {
  const file = inspecting.value?.file;
  inspecting.value = undefined;
  if (file) void openFiles([file]).catch(report);
}
let alive = true;
type TableSource = Pick<Place, 'id' | 'cells' | 'sheet' | 'reading' | 'name'> & { at: number };
async function read(file?: OpenedFile) {
  const { tableSources = [], ...doc } = (await call('runTool', {
    kind: 'words.read',
    handles: file ? [file.handle] : [],
    params: {},
  })) as Review & { tableSources?: TableSource[] };
  for (const { at, ...source } of tableSources) {
    const block = doc.blocks[at];
    if (!block?.table || block.table.original || block.locked || tableSources.filter((s) => s.at === at).length !== 1) continue;
    const place = decodeLink(JSON.stringify({ version: 1, key: crypto.randomUUID(), ...source, table: block.table.rows }));
    if (place) block.table = tableBlock(block.table, place).table;
  }
  return doc;
}
function error(e: unknown) {
  const problem = explain(asError(e));
  message.value = problem.title + ' ' + problem.next;
}
onMounted(async () => {
  busy.value = true;
  try {
    const doc = await read(props.file);
    if (!alive) return;
    if (props.file) void refreshHistory();
    else if (doc.setup) {
      const standard = standardPaper();
      if (standard) Object.assign(doc.setup, standard);
      if (standard && doc.blocks[0]) doc.blocks[0].paper = doc.setup;
    }
    loaded.value = doc;
    saved.value = doc.blocks;
    // The margin opens by itself only for a file that has something in it.
    if (doc.notes?.length || doc.blocks.some((b) => b.before !== undefined || b.comment)) panels.set('review', true, false);
    blocks.value = props.input ? fromInput(props.input).map(clean) : doc.blocks;
    if (props.input?.lettersFrom) letters.value = true;
    index.value = Math.max(0, blocks.value.findIndex(paragraph));
    busy.value = false;
    if (!blocks.value.length) append();
    if (!props.file) focus(index.value);
  } catch (e) {
    error(e);
    if (props.file && alive) emit('refuse', message.value);
  } finally {
    busy.value = false;
  }
});
const bullet = computed(() => markers(blocks.value));
const normalLook = looks.normal;
const sheets = pagesOf(editor, title);
const { begins, here, papers, open: openEdge, watermark } = sheets;
/** Pages as they will be printed, or one long sheet to write a draft on. */
const paged = remembered<boolean>('document.pages', true),
  ruler = remembered<boolean>('document.ruler', true);
const pagesIn = pageCount(props, loaded, blocks, busy, paged);
const stack = pageStack({
  editor,
  sheets,
  on: paged,
  canvas,
  page,
  zoom,
  normal: normalLook,
  looks: { of: looks.of, para: paraLookOf },
});
const { flows, all: allPages, now: pageNow } = stack;
/** The paper as wide as the section at the cursor. */
const paper = computed(() => papers.value[here.value] ?? papers.value.at(-1));
const paperStyle = computed(() => ({
  ...pageStyle(loaded.value?.styles?.page, paper.value, normalLook.value, sheets.book.value),
  ...(paged.value ? { width: stack.width.value + 'px', padding: '0', backgroundColor: 'transparent' } : {}),
}));
const paperColor = computed(
  () => pageStyle(loaded.value?.styles?.page, paper.value, normalLook.value, sheets.book.value).backgroundColor!,
);
/** What the ruler shows of the paragraph at the cursor. A list has the indents of its level. */
const indents = computed(() => {
  const b = selected.value;
  if (!paragraph(b) || b.list || openEdge.value) return;
  const look = mergeLook(paraLookOf(b), directToLook(b.format)),
    twips = (n = 0) => Math.round(n * 20);
  return { indent: twips(look.indentLeftPt), right: twips(look.indentRightPt), first: twips(look.indentFirstPt) };
});
/** The header or footer that is open, on its page. */
const band = ref<InstanceType<typeof EdgeBand>>();
const edgeBlock = computed(() => (openEdge.value ? sheets.look.value : undefined));
/** Text tools work on the header or footer while it is open. */
function markHere(look: Appearance) {
  if (!openEdge.value) return mark(look);
  sheets.mark(look);
  backToEdge();
}
function backToEdge() {
  const { line, side } = sheets.at.value;
  band.value?.go(line, side);
}
const edgeEvents = {
  done: sheets.done,
  kind: (kind: EdgeKind) => openEdge.value && openBand(openEdge.value.part, kind),
  change: sheets.put,
  insert: sheets.insert,
  picture: () =>
    void insertPicture((picture) => {
      sheets.addPicture(picture);
      void nextTick(backToEdge);
    }),
  numbers: () => (numbering.value = true),
  choice: sheets.choice,
  remove: sheets.remove,
  at: (place: typeof sheets.at.value) => (sheets.at.value = place),
};
/** A press into the text leaves the header. */
function leaveEdge(e: FocusEvent) {
  if (openEdge.value && !(e.target as HTMLElement).closest('.edge')) openEdge.value = undefined;
}
function setPages(section?: number) {
  // The settings are those of the section at the cursor.
  if (section !== undefined && section !== here.value + 1) focus([...begins.value].find(([, n]) => n === section)?.[0] ?? 0);
  settingPaper.value = canSetPaper.value;
}
/** Opens the header or footer on the nearest page that shows it. */
function openBand(part: Part, kind?: EdgeKind) {
  if (!canSetPaper.value) return;
  paged.value = true;
  const found = stack.nearest(here.value, kind);
  sheets.start(part, here.value, kind ?? found?.kind, found?.at);
  if (found) void nextTick(() => stack.show(found));
}
/** The keys that mean the same in a header as in the text. */
function edgeKeys(e: KeyboardEvent): boolean {
  if (!openEdge.value || !(e.target instanceof HTMLElement) || !e.target.closest('.edge')) return false;
  const key = e.key.toLowerCase();
  if (!(e.ctrlKey || e.metaKey)) return true;
  const style = ({ b: 'bold', i: 'italic', u: 'underline' } as const)[key];
  if (style) markHere({ [style]: !edgeBlock.value?.format?.[style] });
  else if (key === 'z' || key === 'y') {
    undo(key === 'y' || e.shiftKey);
    backToEdge();
  } else return true;
  e.preventDefault();
  e.stopPropagation();
  return true;
}
/** Another paper can be wider than the one before. */
watch(() => String(paperStyle.value.width), narrow, { flush: 'post' });
const blockLookOf = looks.of;
function paraLookOf(b: Block): Look {
  const bl = blockLookOf(b);
  const run = !b.runs?.length && b.origin !== undefined ? bl?.runs?.[b.origin] : undefined;
  return mergeLook(mergeLook(normalLook.value, bl?.para), run);
}
function object(block: Block) {
  insertItems([block]);
}
function contents() {
  const at = blocks.value.findIndex((b) => b.contents);
  if (at >= 0) {
    goTo(at);
    message.value = 'This document has a contents list. It follows the headings.';
    return;
  }
  insertItems([{ text: '', locked: false, contents: { title: 'Contents', levels: 3 } }]);
}
function goTo(i: number) {
  focus(i);
  void nextTick(() => page.value?.querySelector(`[data-at="${i}"]`)?.scrollIntoView({ block: 'center' }));
}
const isChosen = (i: number) => {
  const s = span.value;
  return !exact.value && !!s && s.start !== s.end && i >= s.start && i <= s.end;
};
/** Everything a paragraph is drawn from. One that has the same as before is passed over, as a long document has thousands. */
const drawnBy = (b: Block, i: number, inFlow: number) => [
  b,
  i,
  index.value === i,
  busy.value,
  b.list && bullet.value[i],
  isChosen(i),
  looks.of(b),
  normalLook.value,
  loaded.value,
  stack.above(i),
  stack.gaps.value[i]!.after,
  paged.value,
  begins.value.get(i),
  !inFlow,
];
function reason(b: Block, i: number) {
  if (b.before !== undefined) return 'Tracked paragraph · Accept or refuse in Review';
  const unseen = looks.of(b)?.unseen;
  if (unseen === 'room')
    return 'This picture is not shown here, because it or all pictures together are too large. The copy keeps it as it is.';
  if (unseen) return 'This picture is of a kind that cannot be shown here. The copy keeps it as it is.';
  return loaded.value?.blocks[b.source ?? i]?.before !== undefined ? 'Resolved · Read only' : 'Kept as it is';
}
/** The dialog begins with the picture whose button was pressed. */
function captionFor(i: number) {
  if (!canInsertHere.value) return;
  index.value = i;
  span.value = undefined;
  caption.value = 'caption';
}
function noBreak(i: number) {
  // Word also keeps a break as a paragraph with nothing else in it.
  if (looks.of(blocks.value[i]!)?.alone) return drop(i);
  const b = blocks.value[i]!,
    { pageBreak: _, ...format } = b.format ?? {};
  replace(i, { ...b, format });
}
function drop(i: number) {
  if (untracked()) return;
  const next = blocks.value.filter((_, j) => j !== i);
  change(next.length ? next : [{ text: '', locked: false }]);
  focus(Math.min(i, blocks.value.length - 1));
}
type Annotation = 'Link' | 'Footnote' | 'Endnote';
const adding = ref<Annotation>(),
  annotation = ref(''),
  existing = ref(false);
function openAnnotation(kind: Annotation) {
  const s = kind === 'Link' ? activeRange() : editor.current();
  const b = blocks.value[s.start];
  if (!paragraph(b) || s.start !== s.end || !s.to || /[\uD800-\uDBFF]/.test(b.text.charAt(s.to - 1))) {
    message.value = kind === 'Link' ? 'Select words in one paragraph first.' : 'Place the cursor after a word in one paragraph.';
    return;
  }
  if (kind === 'Link') annotation.value = pieceAt(b, s.from).link ?? '';
  else {
    const anchor = portion(b, 0, s.to).at(-1);
    if (!anchor) return;
    if (kind === 'Endnote' ? anchor.footnote : anchor.endnote) {
      message.value = 'There is already a note here. Remove it first or choose a different place.';
      return;
    }
    annotation.value = runNote(anchor) ?? '';
  }
  existing.value = !!annotation.value;
  adding.value = kind;
}
const validAnnotation = computed(() =>
  adding.value === 'Link'
    ? !annotation.value || allowedLink(annotation.value.trim())
    : !/[\p{Cc}\p{Cs}\ufffe\uffff]/u.test(annotation.value) && new TextEncoder().encode(annotation.value).length <= 4096,
);
function annotate() {
  if (!validAnnotation.value) return;
  const value = annotation.value.trim() || undefined;
  if (adding.value === 'Link') return void closeAnnotation(() => mark({ link: value }));
  const s = editor.current(),
    b = blocks.value[s.start];
  if (!paragraph(b) || (!value && !existing.value)) return;
  const look = adding.value === 'Footnote' ? { footnote: value } : { endnote: value };
  void closeAnnotation(() => {
    replace(s.start, applyStyle(b, 0, s.to, look));
    settle();
  });
}
/** The words were selected before the dialog opened, and the keyboard goes back to them. */
async function closeAnnotation(then = settle) {
  const kept = span.value;
  adding.value = undefined;
  await nextTick();
  span.value = kept;
  then();
}
function insertTable() {
  object(tableBlock({ header: true, rows: Array.from({ length: 3 }, () => ['', '', '']) }));
}
async function insertPicture(into = (picture: Picture) => object({ text: '', locked: false, picture })) {
  if (!ready.value || draft.value.trim()) return;
  busy.value = true;
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['image'], only: ['png', 'jpg', 'jpeg', 'jfif'] });
    if (!file || !alive) return;
    const picture = (await call('runTool', { kind: 'words.picture', handles: [file.handle], params: {} })) as Picture;
    if (!alive) return;
    busy.value = false;
    into(picture);
    message.value = 'Added a reduced PNG without camera metadata. The original picture is unchanged.';
  } catch (e) {
    error(e);
  } finally {
    busy.value = false;
  }
}
const showPagesButton = useTemplateRef<InstanceType<typeof ToolButton>>('showPagesButton');
function showPages(on: boolean) {
  const wasOpen = pages.value;
  pages.value = on;
  if (on) {
    panel.value = false;
    void nextTick(() => preview.value?.focus());
  } else if (wasOpen) {
    void nextTick(() => {
      (showPagesButton.value?.$el as HTMLButtonElement | undefined)?.focus();
    });
  }
}
function find() {
  quiet.value = false;
  rail.value = true;
  void nextTick(() => shell.value?.querySelector<HTMLInputElement>('.outline input[type=search]')?.focus());
}
function closeOutline() {
  rail.value = false;
  void nextTick(settle);
}
const tracked = shallowRef<Tracked>();
// Positions belong to this comparison only, never to the saved copy or a later edit.
watch(blocks, () => (tracked.value = undefined), { flush: 'sync' });
const restoration = shallowRef<{ snapshot: Block[]; name: string; changes: { i: number; text: string }[] }>();
const choice = ref(0);
const earlier = computed(() => restoration.value?.changes[choice.value]);
function restoreText() {
  const plan = restoration.value,
    item = earlier.value;
  restoration.value = undefined;
  if (!ready.value || !plan || !item || blocks.value !== plan.snapshot || draft.value.trim() || openEdge.value) {
    message.value = 'The copy changed. Choose the earlier file again.';
    return;
  }
  const { i, text } = item,
    suggest = mode.value === 'suggest';
  const next = blocks.value.slice(),
    current = next[i]!;
  next[i] = edit(current, text, suggest, settings.author);
  // A paragraph has one author and date for both its comment and its suggestion.
  if (suggest && current.comment) next[i] = { ...next[i], author: current.author, date: current.date };
  const encoder = new TextEncoder();
  if (
    next[i].text !== text ||
    next.reduce((size, b) => size + encoder.encode(b.text).length, 0) > 2 << 20 ||
    next.reduce((count, b) => count + (b.runs?.length ?? 0), 0) > 100_000
  ) {
    message.value = 'This copy cannot hold the earlier text. Nothing changed.';
    return;
  }
  change(next);
  if (suggest) panel.value = true;
  pages.value = false;
  message.value = `${suggest ? 'Suggested' : 'Restored'} the earlier text of paragraph ${i + 1}. Undo to go back.`;
  void nextTick(() => focus(i));
}
async function older(restore: boolean) {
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
    if (!restore) tracked.value = undefined;
    const result = compare(blocks.value, doc.blocks);
    if (typeof result === 'string') {
      message.value = result;
      return;
    }
    const { changes } = result;
    if (restore) {
      if (!changes.length) {
        // Wording is offered one paragraph at a time; a missing paragraph comes back from the margin instead.
        if (result.removed.length) {
          tracked.value = { moves: result.moves, added: result.added, removed: result.removed };
          openReview();
          message.value = 'No changed wording to restore. A missing paragraph can be brought back in the review margin.';
        } else message.value = 'No changed wording to restore. Moved text and existing suggestions stay as they are.';
        return;
      }
      choice.value = Math.max(
        0,
        changes.findIndex((c) => c.i === index.value),
      );
      restoration.value = { snapshot: blocks.value, name: file.name, changes };
      return;
    }
    if (!changes.length && !result.moves.length && !result.added.length && !result.removed.length) {
      message.value = 'No new differences in matching paragraphs. Existing suggestions are unchanged.';
      return;
    }
    if (changes.length) {
      const next = blocks.value.slice(),
        date = new Date().toISOString();
      for (const { i, text } of changes) {
        const b = next[i]!;
        next[i] = { ...b, before: text, date: b.date ?? date, author: b.author ?? settings.author };
      }
      busy.value = false;
      change(next);
    }
    tracked.value = { moves: result.moves, added: result.added, removed: result.removed };
    openReview();
    const missing = result.removed.length,
      fresh = result.added.length;
    message.value =
      `Compared paragraph text with ${file.name}. Formatting and objects were not compared.` +
      (changes.length ? ' Refuse a new suggestion to restore its earlier wording.' : ' No wording changed.') +
      (missing
        ? ` ${missing === 1 ? 'One paragraph is' : missing + ' paragraphs are'} missing here. Restore one from the review margin.`
        : '') +
      (fresh ? ` ${fresh === 1 ? 'One paragraph is' : fresh + ' paragraphs are'} new here.` : '');
  } catch (e) {
    error(e);
  } finally {
    busy.value = false;
  }
}
async function save(format = 'docx', selection?: { pages: number[]; pageCount: number }): Promise<boolean> {
  if (!ready.value) return false;
  if (draft.value.trim()) {
    panel.value = true;
    message.value = 'Add or clear the comment before saving.';
    return false;
  }
  const snapshot = blocks.value;
  busy.value = true;
  message.value = '';
  try {
    const choice = await call('pickSave', {
      name: title.value.replace(/\.docx$/i, '') + (props.file ? ' (edited)' : '') + '.' + format,
    });
    if (!choice || !alive) return false;
    const tableSources =
      format === 'docx'
        ? snapshot.flatMap((block, at) => {
            const place = block.table && linkOf(block.table);
            if (!place?.cells) return [];
            const { id, cells, sheet, reading } = place;
            return [{ at, id, cells, sheet, reading }];
          })
        : undefined;
    const result = (await call('runTool', {
      kind: 'words.save',
      saveGrant: choice.grant,
      handles: props.file ? [props.file.handle] : [],
      params: {
        revision: loaded.value!.revision,
        comments: loaded.value!.comments,
        blocks: snapshot,
        format,
        ...selection,
      },
    })) as { warnings: Warning[]; tableReceipt?: string };
    let linksSaved = !tableSources?.length || !!result.tableReceipt;
    if (format === 'docx') {
      discard();
      saved.value = snapshot;
      savedOnce.value = true;
      lastCopy.value = { grant: choice.grant, name: choice.name ?? title.value, blocks: snapshot };
      if (result.tableReceipt && tableSources) {
        // This separate, private write cannot invalidate the saved document.
        await call('rememberTables', { grant: choice.grant, receipt: result.tableReceipt, tables: tableSources }).catch(() => {
          linksSaved = false;
        });
      }
    }
    const output = selection ? `PDF (${selection.pages.length} of ${selection.pageCount} pages)` : format.toUpperCase();
    message.value =
      (format === 'docx'
        ? !linksSaved
          ? 'Word copy saved. Could not update the private spreadsheet links.'
          : 'Word copy saved.'
        : 'Exported ' + output + ' with proposed wording. Save a Word copy to keep review marks.') +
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
    // With a file, the original pages take the place on screen and this copy waits as it is.
    if (dirty.value && !props.file) leave.value = true;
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
const canInsert = computed(() => ready.value && !draft.value.trim());
const canSetPaper = computed(() => !props.file || !!loaded.value?.setup);
const canWriteLetters = computed(() => canInsert.value && blocks.value.some(paragraph));
const pending = computed(() => blocks.value.filter((b) => b.before !== undefined).length);
const remarks = computed(
  () => blocks.value.filter((b) => b.before !== undefined || b.comment).length + (loaded.value?.notes?.length ?? 0),
);
const sendTo = useTemplateRef<InstanceType<typeof SendTo>>('sendTo');
const chosen = () => chosenWords(blocks.value, editor.current());
/** A link to the file keeps a short quote. Longer words, and those of a new document, go along as text. */
const quote = computed(() => {
  const text = span.value && props.file ? chosen() : '';
  return text.length <= 200 ? text : '';
});
/** Lists, links and the like belong to the text, so they wait while a header is open. */
const canText = computed(() => canFormat.value && !openEdge.value),
  canInsertHere = computed(() => canInsert.value && !openEdge.value);
const baseMenus = wordMenus(
  { ...editor, mark: markHere, canFormat: canText, activeFormat: computed(() => edgeBlock.value ?? activeFormat.value) },
  {
    inEdge: computed(() => !!openEdge.value),
    file: !!props.file,
    pending,
    rail,
    pages,
    panel,
    canInsert: canInsertHere,
    canSetPaper,
    canWriteLetters,
    save,
    close,
    find,
    details: () => (details.value = true),
    check: () => (checking.value = true),
    field: () => (field.value = true),
    bibliography: () => (bibliography.value = true),
    caption: (reference) => (caption.value = reference ? 'reference' : 'caption'),
    symbol: () => (symbol.value = true),
    styles: () => (styles.value = true),
    shelf: (kind) => (keeping.value = kind),
    inspect: () => void inspect(),
    canInspect: computed(() => !!lastCopy.value),
    paragraph: () => (settingParagraph.value = true),
    showPages,
    toggleReview,
    quiet,
    paged,
    ruler,
    setPaper: () => setPages(),
    edge: openBand,
    numbers: () => (numbering.value = true),
    divide: sheets.divide,
    picture: () => insertPicture(),
    table: insertTable,
    note: openAnnotation,
    contents,
    letters: () => (letters.value = true),
    older,
    sendTo: () => sendTo.value?.start(),
    remind: () => void sendTo.value?.remindMe(),
    resolveAll: (accept) => change(blocks.value.map((b) => (b.before !== undefined ? resolve(b, accept) : b))),
  },
);
const spelling = ref(false);
const menus = computed(() => ({
  ...baseMenus.value,
  Tools: [
    { label: 'Check spelling', disabled: !canInsertHere.value || pages.value, run: () => (spelling.value = true) },
    ...baseMenus.value.Tools!,
  ],
}));
const reviewMargin = useTemplateRef<InstanceType<typeof ReviewMargin>>('reviewMargin');
const reviewButton = useTemplateRef<HTMLButtonElement>('reviewButton');
function openReview() {
  checking.value = false;
  quiet.value = false;
  pages.value = false;
  panel.value = true;
  void nextTick(() => reviewMargin.value?.focus());
}
function toggleReview() {
  panel.value = pages.value || !panel.value;
  pages.value = false;
  void nextTick(() => {
    if (panel.value) reviewMargin.value?.focus();
    else reviewButton.value?.focus();
  });
}
</script>
<template>
  <section ref="shell" class="writer" :class="{ quiet }" data-studio="document" aria-label="Word copy" @keydown="keys">
    <StudioHeader kind="document" :name="title" :state="status" :menus="menus">
      <template #actions>
        <button class="btn" :disabled="!ready" @click="save('pdf')">
          <AppIcon name="doc" :size="17" />{{ preview?.choosing ? 'Save full PDF' : 'Save as PDF' }}
        </button>
        <button class="btn primary" :disabled="!ready" @click="save()"><AppIcon name="save" :size="17" />Save copy</button>
      </template>
      <template #toolbar>
        <ToolRow>
          <ToolGroup :line="false">
            <ToolButton name="Outline" icon="sidebar" :on="rail" @click="rail = !rail" />
            <ToolButton name="Undo" icon="undo" combo="Mod+Z" :disabled="busy || !back.length" @click="undo()" />
            <ToolButton name="Redo" icon="redo" combo="Mod+Shift+Z" :disabled="busy || !forward.length" @click="undo(true)" />
          </ToolGroup>
          <WordFormat
            v-if="edgeBlock ?? activeFormat"
            :block="(edgeBlock ?? activeFormat)!"
            :disabled="!edgeBlock && !canFormat"
            :edge="!!edgeBlock"
            @change="format"
            @apply="markHere"
          />
          <ToolGroup :rank="2" :line="false">
            <ToolButton
              name="Bulleted list"
              hint="Bulleted list · Tab to nest"
              icon="bullets"
              :on="selected?.list?.kind === 'bullet'"
              :disabled="!canText"
              @click="listStyle('bullet')"
            />
            <ToolButton
              name="Numbered list"
              hint="Numbered list · Tab to nest"
              icon="numbers"
              :on="selected?.list?.kind === 'number'"
              :disabled="!canText"
              @click="listStyle('number')"
            />
            <ToolButton name="Indent less" icon="indent-less" :disabled="!canText" @click="indent(-1)" />
            <ToolButton name="Indent more" icon="indent-more" :disabled="!canText" @click="indent(1)" />
          </ToolGroup>
          <ToolGroup :rank="3">
            <ToolButton
              name="Insert link"
              :hint="
                combo('palette') === 'Mod+K' ? 'Insert link in a paragraph; elsewhere, find a tool' : 'Insert link in a paragraph'
              "
              icon="link"
              combo="Mod+K"
              :disabled="!canText"
              @click="openAnnotation('Link')"
            />
            <ToolButton
              name="Insert picture"
              hint="Insert a reduced PNG or JPEG copy without camera metadata"
              icon="image"
              :disabled="!canInsertHere"
              @click="insertPicture()"
            />
            <ToolButton
              name="Insert table"
              hint="Insert table at the cursor"
              icon="table"
              :disabled="!canInsertHere"
              @click="insertTable"
            />
          </ToolGroup>
          <ToolGroup :rank="4">
            <ToolButton name="Clear formatting" icon="clear-format" :disabled="!canText" @click="clear" />
            <ToolButton
              name="Page setup"
              hint="Paper, margins, columns and look of the pages"
              icon="page"
              :disabled="!ready || !canSetPaper"
              @click="setPages()"
            />
          </ToolGroup>
          <div class="grow" />
          <ToolGroup :rank="1" :line="false">
            <ToolButton name="Find and replace" icon="search" combo="Mod+F" @click="find" />
            <ToolButton
              ref="showPagesButton"
              name="PDF preview"
              hint="The pages as they are saved as a PDF"
              icon="book"
              :on="pages"
              :disabled="!ready"
              @click="showPages(!pages)"
            />
          </ToolGroup>
          <ToolGroup :line="false">
            <select v-model="mode" class="mode" aria-label="Writing mode">
              <option value="edit">Editing</option>
              <option value="suggest">Suggesting</option>
            </select>
            <SendTo
              v-if="ready"
              ref="sendTo"
              writing
              :title="title"
              :file="file"
              :quote="quote || undefined"
              :text="quote ? undefined : () => plainText(chosen())"
              :task-words="chosen"
            />
            <button
              ref="reviewButton"
              class="btn quiet"
              title="Changes and comments"
              :aria-label="'Review (' + remarks + ')'"
              :aria-pressed="panel && !pages"
              :aria-expanded="panel && !pages"
              @click="toggleReview"
            >
              <AppIcon name="note" :size="18" /><span class="wide">Review</span
              ><template v-if="remarks">&nbsp;({{ remarks }})</template>
            </button>
          </ToolGroup>
        </ToolRow>
      </template>
    </StudioHeader>
    <div v-if="issue" class="status" role="status">{{ issue }}</div>
    <div v-if="message" class="status" role="status">
      {{ message }}
      <button v-if="lastCopy && !dirty && !busy" type="button" class="btn quiet" @click="inspect">Check the saved copy</button>
    </div>
    <div v-if="loaded?.blocks.some((b) => b.hidden)" class="status">
      Hidden text stays in the Word copy. Letters omit paragraphs with hidden text.
    </div>
    <div class="desk">
      <OutlinePanel v-if="rail && !quiet" :editor="editor" :in-edge="!!openEdge" @close="closeOutline" />
      <div ref="canvas" class="canvas scroll">
        <PageRuler
          v-if="ruler && paged && loaded && paper && !quiet"
          class="over"
          :paper="paper"
          :zoom="zoom"
          :indents="indents"
          :rtl="!!selected && fromRight(selected, looks.of(selected)?.para)"
          :margins="canSetPaper"
          :disabled="busy"
          @margin="sheets.margin"
          @indent="mark"
        />
        <article
          ref="page"
          :class="['paper-sheet', { several, paged }]"
          :style="[paperStyle, { zoom: zoom / 100, '--zoom': zoom / 100 }]"
          @copy="clipboard"
          @cut="clipboard"
          @focusin="leaveEdge"
          @mousedown="drag.down"
          @mousemove="drag.move"
          @mouseup="drag.up"
        >
          <p v-if="!loaded" class="paper-status">
            {{ busy ? 'Opening the copy…' : 'Return to the preview to read this document.' }}
          </p>
          <template v-else>
            <div
              v-for="b of stack.edges.value"
              :key="b.key"
              :ref="(el) => stack.weigh(b.key, el)"
              class="weighed"
              inert
              :style="b.style"
            >
              <EdgeBand
                :part="b.part"
                :edge="b.edge"
                copy
                :open="false"
                disabled
                :kinds="[]"
                :kind="b.kind"
                :section="1"
                :sections="1"
                :follows="false"
                :normal="normalLook"
                :sample="sheets.sample"
              />
            </div>
            <PageFlow
              v-for="(f, n) of flows"
              :key="n"
              :on="paged"
              :blocks="f.blocks"
              :about="f.about"
              :paper="papers[f.section]!"
              :mirrored="sheets.book.value.mirrored"
              :pages="f.pages"
              :room="stack.room.value"
              :color="paperColor"
              :border="frame(papers[f.section])"
              :from="f.from"
              :to="f.to"
              :editing="f.editing"
              :fresh="stack.fresh.value"
              :larger="stack.larger.value"
              :style="paged && n ? { marginTop: GAP + 'px' } : undefined"
              @laid="stack.laid(n, $event)"
            >
              <template #behind="{ page: p }">
                <div v-if="stack.mark(p)" class="watermark" aria-hidden="true">
                  <span>{{ stack.mark(p) }}</span>
                </div>
              </template>
              <template #edge="{ part, page: p }">
                <div v-if="part === 'headers' && stack.cause(p)" class="turn" contenteditable="false">
                  <template v-if="stack.cause(p)!.section">
                    <span>Section {{ p.section + 1 }}</span>
                    <button type="button" class="btn quiet" :disabled="busy" @click="setPages(p.section + 1)">Page setup</button>
                    <button type="button" class="btn quiet" :disabled="busy" @click="sheets.unite(stack.cause(p)!.at)">
                      Join with the one before
                    </button>
                  </template>
                  <template v-else>
                    <span>Page break</span>
                    <button
                      v-if="!stack.cause(p)!.kept"
                      type="button"
                      class="btn quiet"
                      :disabled="busy"
                      @click="noBreak(stack.cause(p)!.at)"
                    >
                      Remove
                    </button>
                  </template>
                </div>
                <EdgeBand
                  v-if="canSetPaper"
                  :ref="(el) => sheets.isOpen(part, p.at) && (band = el as typeof band)"
                  :part="part"
                  v-bind="sheets.view(part, p)"
                  :open="sheets.isOpen(part, p.at)"
                  :disabled="busy"
                  :sections="papers.length"
                  :normal="normalLook"
                  :sample="stack.sample(p)"
                  @open="sheets.start(part, p.section, p.kind, p.at)"
                  v-on="edgeEvents"
                />
              </template>
              <WordBlock
                v-for="(b, j) of f.blocks"
                :key="keyOf[f.first + j]"
                v-memo="drawnBy(b, f.first + j, j)"
                :editor="editor"
                :block="b"
                :index="f.first + j"
                :active="index === f.first + j"
                :disabled="busy"
                :mark="b.list ? bullet[f.first + j] : undefined"
                :chosen="isChosen(f.first + j)"
                :look="paraLookOf(b)"
                :block-look="looks.of(b)"
                :normal="normalLook"
                :before="stack.above(f.first + j)"
                :after="stack.gaps.value[f.first + j]!.after"
                :reason="b.locked ? reason(b, f.first + j) : ''"
                @go="goTo"
                @drop="drop(f.first + j)"
                @caption="captionFor(f.first + j)"
              >
                <div
                  v-if="begins.has(f.first + j) && (!paged || j)"
                  :class="['break', 'section', { thin: paged }]"
                  contenteditable="false"
                >
                  <span>Section {{ begins.get(f.first + j) }}</span>
                  <button type="button" class="btn quiet" :disabled="busy" @click="setPages(begins.get(f.first + j))">
                    Page setup
                  </button>
                  <button type="button" class="btn quiet" :disabled="busy" @click="sheets.unite(f.first + j)">
                    Join with the one before
                  </button>
                </div>
                <div v-if="!paged && b.format?.pageBreak" class="break section" contenteditable="false">
                  <span>Page break</span>
                  <button type="button" class="btn quiet" :disabled="busy" @click="noBreak(f.first + j)">Remove</button>
                </div>
              </WordBlock>
            </PageFlow>
          </template>
        </article>
      </div>
      <WordPages
        v-if="pages && loaded && !quiet"
        ref="preview"
        :blocks="blocks"
        :file="file"
        :comments="loaded.comments"
        :revision="loaded.revision"
        :saving="busy"
        @save="save('pdf', $event)"
        @close="showPages(false)"
      />
      <ReviewMargin
        v-if="panel && !pages && !quiet"
        ref="reviewMargin"
        :editor="editor"
        :tracked="tracked"
        @close="toggleReview"
      />
    </div>
    <StatusBar v-model:zoom="zoom" :fit="fitWidth" :whole="paged ? fitPage : undefined">
      <button
        v-if="paged"
        type="button"
        class="btn quiet"
        title="Pages on screen. Word can end a page elsewhere"
        @click="stack.toCaret"
      >
        Page {{ (pageNow + 1).toLocaleString() }} of {{ allPages.length.toLocaleString() }}
      </button>
      <button
        v-else-if="pagesIn.count.value"
        type="button"
        class="btn quiet"
        :title="pagesIn.old.value ? 'The document has changed. Count again' : 'Pages of the PDF. Word may break them elsewhere'"
        @click="pagesIn.measure"
      >
        {{ pagesIn.old.value ? 'About ' : '' }}{{ pagesIn.count.value.toLocaleString() }}
        {{ pagesIn.count.value === 1 ? 'page' : 'pages' }}
      </button>
      <span>{{ words.toLocaleString() }} {{ words === 1 ? 'word' : 'words' }}</span>
      <span>{{ paragraphs.toLocaleString() }} {{ paragraphs === 1 ? 'paragraph' : 'paragraphs' }}</span>
      <template #right
        ><button v-if="quiet" type="button" class="btn quiet" @click="quiet = false">Show the tools</button></template
      >
    </StatusBar>
    <SelectionBar
      :editor="editor"
      :page="page"
      :comments="!!loaded?.comments"
      @link="openAnnotation('Link')"
      @comment="startComment"
    />
    <InsertMenu
      v-if="slashOpen && visible"
      ref="slashList"
      :items="slashItems"
      :query="slashQuery"
      :place="slashOpen.place"
      @pick="slash.pick"
    />
    <ModalDialog v-if="previous && loaded" title="Recover unsaved changes?" @close="resume">
      <p>An earlier editing session left a copy on this computer. The original stays unchanged.</p>
      <p v-if="previous.blocks.some((b) => b?.table)">{{ tableNotice }}</p>
      <div class="row">
        <button class="btn" @click="discard">Discard changes</button
        ><button class="btn primary" @click="resume">Recover changes</button>
      </div>
    </ModalDialog>
    <SymbolList
      v-if="symbol"
      @close="symbol = false"
      @pick="
        symbol = false;
        insertWords($event);
      "
    />
    <StyleSettings v-if="styles" :editor="editor" @close="styles = false" />
    <SavedTexts
      v-if="keeping"
      :editor="editor"
      :kind="keeping"
      :name="title"
      :from-file="!!file"
      :disabled="!canInsertHere"
      @close="keeping = undefined"
    />
    <SavedCopy
      v-if="inspecting"
      :name="inspecting.name"
      :report="inspecting.report"
      :problem="inspecting.problem"
      :can-open="!!inspecting.file"
      @open="openCopy"
      @close="closeCopy"
    />
    <ModalDialog v-if="restoration && earlier" title="Restore paragraph from DOCX" @close="restoration = undefined">
      <strong class="clip">{{ restoration.name }}</strong>
      <select v-model="choice" class="input" aria-label="Paragraph to restore">
        <option v-for="(item, n) in restoration.changes" :key="item.i" :value="n">Paragraph {{ item.i + 1 }}</option>
      </select>
      <div aria-live="polite">
        <strong>Current text</strong>
        <p class="wording scroll" dir="auto">{{ restoration.snapshot[earlier.i]!.text || '(Empty paragraph)' }}</p>
        <strong>Earlier text</strong>
        <p class="wording scroll" dir="auto">{{ earlier.text || '(Empty paragraph)' }}</p>
      </div>
      <small>Only the words change. No formatting or objects are copied. Save a Word copy to keep this version.</small>
      <div class="actions">
        <button class="btn" @click="restoration = undefined">Cancel</button>
        <button class="btn primary" @click="restoreText">{{ mode === 'suggest' ? 'Suggest text' : 'Restore text' }}</button>
      </div>
    </ModalDialog>
    <ShareCheck v-if="checking" :editor="editor" @close="checking = false" @review="openReview" />
    <SpellingReview v-if="spelling" :editor="editor" @close="spelling = false" />
    <ParagraphSettings v-if="settingParagraph" :editor="editor" :papers="papers" @close="settingParagraph = false" />
    <Bibliography v-if="bibliography" :editor="editor" :disabled="!canInsertHere" @close="bibliography = false" />
    <Captions
      v-if="caption"
      :editor="editor"
      :reference="caption === 'reference'"
      :disabled="!canInsertHere"
      @close="caption = undefined"
    />
    <RepeatedField
      v-if="field"
      :editor="editor"
      :disabled="!canInsertHere"
      @close="field = false"
      @insert="
        field = false;
        insertWords($event);
      "
    />
    <AboutDocument v-if="details" :editor="editor" @close="details = false">
      <strong class="clip">{{ title }}</strong>
      <p>{{ status }} · {{ papers.length }} {{ papers.length === 1 ? 'section' : 'sections' }}</p>
      <p>
        Body text, including tables and proposed changes:<br />
        {{ words.toLocaleString() }} {{ words === 1 ? 'word' : 'words' }} · {{ characters.toLocaleString() }}
        {{ characters === 1 ? 'character' : 'characters' }} including spaces
      </p>
      <p>
        {{ pending }} pending {{ pending === 1 ? 'suggestion' : 'suggestions' }} · {{ comments }}
        {{ comments === 1 ? 'comment' : 'comments' }}
      </p>
      <p v-if="comments || pending">Word keeps comments and suggestions. PDF and text use the proposed wording.</p>
      <p v-if="loaded?.blocks.some((b) => b.hidden)">The Word copy keeps hidden text.</p>
    </AboutDocument>
    <ModalDialog v-if="adding" :title="adding" @close="closeAnnotation()">
      <form class="annotation" @submit.prevent="annotate">
        <label
          >{{ adding === 'Link' ? 'Web or email address' : adding + ' text'
          }}<input
            class="input"
            v-model="annotation"
            :maxlength="adding === 'Link' ? 2048 : 4096"
            :placeholder="adding === 'Link' ? 'https://…' : 'Write a note'"
            :aria-invalid="!validAnnotation"
            :aria-describedby="!validAnnotation ? 'word-annotation-error' : 'word-annotation-hint'"
        /></label>
        <p v-if="!validAnnotation" id="word-annotation-error" role="alert">
          {{
            adding === 'Link' ? 'Use https://, http:// or mailto: without sign-in details.' : 'Use a shorter note on one line.'
          }}
        </p>
        <p v-else-if="adding === 'Link'" id="word-annotation-hint">The address is saved in the copy. Nothing is opened.</p>
        <p v-else id="word-annotation-hint">
          Shown below the paragraph here. In Word, look
          {{ adding === 'Footnote' ? 'at the foot of the page' : 'at the end of the document' }}.
          <template v-if="existing">Clear the text to remove it.</template>
        </p>
        <div class="row">
          <button type="button" class="btn" @click="closeAnnotation()">Cancel</button
          ><button type="submit" class="btn primary" :disabled="!validAnnotation || (!existing && !annotation.trim())">
            {{ existing && !annotation.trim() ? 'Remove' : 'Apply' }}
          </button>
        </div>
      </form>
    </ModalDialog>
    <PageSetup
      v-if="settingPaper && blocks[0] && paper"
      :paper="paper"
      :book="sheets.book.value"
      :watermark="watermark"
      :sections="papers.length"
      :section="here + 1"
      :divides="sheets.divides.value"
      @close="settingPaper = false"
      @apply="
        (...now) => {
          settingPaper = false;
          sheets.apply(...now);
        }
      "
    />
    <PageNumbers
      v-if="numbering && blocks[0]"
      :now="sheets.numbers.value"
      @close="numbering = false"
      @apply="
        (now) => {
          numbering = false;
          sheets.number(now);
        }
      "
      @remove="
        numbering = false;
        sheets.noNumbers();
      "
    />
    <Letters
      :initial="props.input?.lettersFrom"
      :initial-scope="props.input?.letterScope"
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
/* On a smaller window the tools to insert something need this room more than the words beside two icons. */
@media (max-width: 1500px) {
  .writer :deep(.tool-row .send span),
  .writer .tool-row .wide {
    display: none;
  }
}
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
small {
  font-size: 12px;
  color: var(--muted);
  font-weight: 400;
  display: block;
}
.canvas {
  background: var(--stage);
  flex: 1;
  min-width: 0;
  overflow: auto;
  padding: 24px;
}
.canvas > .over {
  position: sticky;
  z-index: 6;
  top: -1px;
  margin: -16px auto 8px;
}
.canvas:has(> .over) {
  scroll-padding-top: 66px;
}
article.paper-sheet {
  position: relative;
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
article.paged {
  min-height: 0;
  border: 0;
  box-shadow: none;
}
/* Shown nowhere. How high a header is decides where the text begins. */
.weighed {
  position: absolute;
  visibility: hidden;
}
/* In the gap before the page. */
.turn {
  position: absolute;
  top: -30px;
  left: 0;
  right: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  height: 28px;
  font: 12px var(--font);
  color: var(--muted);
}
/* A small page makes the button small too. What can be pressed stays 24 pixels high, and grows away from the page below. */
.turn .btn::after {
  content: '';
  position: absolute;
  inset: auto 0 0;
  height: max(100%, 24px / var(--zoom, 1));
}
.turn .btn {
  position: relative;
  height: 24px;
  padding: 0 8px;
  font-size: 12px;
  color: var(--ink);
}
.watermark {
  position: absolute;
  inset: 0;
  overflow: hidden;
  pointer-events: none;
}
.watermark span {
  position: absolute;
  top: 50%;
  left: 50%;
  font-size: 72pt;
  line-height: 1;
  color: #7f8b97;
  opacity: 0.28;
  white-space: nowrap;
  transform: translate(-50%, -50%) rotate(-45deg);
}
.section {
  display: flex;
  align-items: center;
  gap: 8px;
  font-family: var(--font);
}
.section .btn {
  font-size: 12px;
  color: #0563c1;
}
.paper-status {
  color: #5c6675;
}
@container (max-width: 720px) {
  .wide {
    display: none;
  }
}
.quiet :deep(.commands),
.quiet :deep(.menu) {
  display: none;
}
/* All lines of a longer selection get one colour, also the one the browser marks by itself. */
.several :deep(::selection) {
  background: transparent;
}
.wording {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 18vh;
  overflow: auto;
}
.annotation .input {
  display: block;
  width: 100%;
  margin: 12px 0;
}
.para,
.block textarea,
.locked {
  border: 1px dashed #cbd5e1;
  max-height: 230px;
  overflow: auto;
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
  .canvas {
    padding: 12px;
  }
}
@container (max-width:740px) {
  .desk {
    flex-wrap: wrap;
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
/* Only as wide as the chosen word, so that more tools fit in the row. */
.mode {
  field-sizing: content;
}
/* A section that goes on in the middle of a page takes no room there, as on paper. */
.break.thin {
  position: absolute;
  z-index: 2;
  top: 0;
  right: 0;
  margin: 0;
  padding: 0 8px;
  border: 0;
  background: rgb(255 255 255 / 80%);
  opacity: 0.6;
}
.break.thin:hover,
.break.thin:focus-within {
  opacity: 1;
}
.break {
  border-top: 1px dashed #94a3b8;
  font-size: 12px;
  color: #5c6675;
  margin: 12px 0;
}
</style>
