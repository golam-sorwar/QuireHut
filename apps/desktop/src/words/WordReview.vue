<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Warning } from '@/bindings/Warning';
import { call, asError } from '@/lib/bridge';
import { explain, note } from '@/lib/format';
import { modals, useShortcuts, useVisible } from '@/lib/shortcuts';
import { refreshHistory, savers, unsaved, settings } from '@/lib/store';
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
import { blockStyle, display, fromInput, fromRight, mergeLook, pageStyle, paragraph, tableBlock, type Picture } from './layout';
import { clean } from './clean';
import { rowKeys } from './rows';
import WordTable from './WordTable.vue';
import ContentsList from './ContentsList.vue';
import { pageCount } from './pageCount';
import WordPicture from './WordPicture.vue';
import WordFormat from './WordFormat.vue';
import WordPages from './WordPages.vue';
import WordPaper from './WordPaper.vue';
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
import { pieceAt, markers, spliceText } from './runs';
import WordLine from './WordLine.vue';
import OutlinePanel from './OutlinePanel.vue';
import ReviewMargin from './ReviewMargin.vue';
import { wordMenus } from './menus';
import { allowedLink } from './clipboard';
import { compare, edit, resolve, type Block, type Look, type Review } from './review';

const props = defineProps<{ id: string; file?: OpenedFile; input?: WordInput }>();
const emit = defineEmits<{ close: []; refuse: [reason: string] }>();
const letters = ref(false),
  settingPaper = ref(false);
const title = computed(
  () => props.file?.name ?? (props.input?.name ? props.input.name.replace(/\.docx$/i, '') + '.docx' : 'Untitled.docx'),
);
const pages = ref(false);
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
const editor = wordEditor({
  page: () => page.value,
  review: () => {
    panel.value = true;
  },
  suggested: () => {
    if (!pages.value) panel.value = true;
  },
});
const { blocks, saved, loaded, index, span, message, busy, draft, mode, back, forward } = editor;
const { selected, ready, canFormat, activeFormat } = editor;
const { change, replace, input, undo, focus, append, capture, activeRange, mark, format, listStyle, indent, clear } = editor;
const { choose, insertItems, clipboard, paste, looks, typeInto, settle, pageBreak, untracked } = editor;
const visible = useVisible(),
  keyOf = rowKeys(blocks);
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
  typeKeys(e);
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
watch(several, async (on) => {
  // A plain paragraph changes into one that can show part of itself as selected. The keyboard stays with it.
  if (!on) return;
  await nextTick();
  page.value?.querySelector<HTMLElement>('[data-at="' + index.value + '"]')?.focus({ preventScroll: true });
});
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
function insertWords(words: string) {
  const s = editor.current(),
    b = selected.value;
  if (!b || s.start !== s.end) return;
  replace(s.start, spliceText(b, s.from, s.to, words));
  focus(s.start, s.from + words.length);
}
async function startComment() {
  panel.value = true;
  await nextTick();
  shell.value?.querySelector<HTMLElement>('#word-comment')?.focus();
}
const counted = new WeakMap<Block, number>();
/** Counted once for each paragraph, so a long document costs no more per letter than a short one. */
function wordsIn(b: Block) {
  let n = counted.get(b);
  if (n === undefined) counted.set(b, (n = b.text.match(/\S+/gu)?.length ?? 0));
  return n;
}
const words = computed(() => blocks.value.reduce((sum, b) => sum + wordsIn(b), 0));
const pagesIn = pageCount(props, loaded, blocks, busy);
const paragraphs = computed(() => blocks.value.filter((b) => !b.table && !b.picture && !b.contents).length);
const dirty = computed(() => blocks.value !== saved.value || !!draft.value.trim());
const { available, issue, resume, discard } = useWordRecovery<{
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
    const next = file && (value.looks === LOOKS ? value.blocks : refill(value.blocks, file));
    if (!next?.length) {
      message.value = 'This file has changed. Its recovery copy cannot be applied safely.';
      return;
    }
    change(next);
    index.value = Math.max(0, Math.min(value.index, next.length - 1));
    draft.value = value.draft;
    message.value = 'Recovered your changes. Save a copy to keep them.';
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
    if (props.file) void refreshHistory();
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
const currentSetup = computed(() => blocks.value[0]?.section ?? blocks.value[0]?.paper ?? loaded.value?.setup);
const normalLook = computed<Look | undefined>(() => loaded.value?.styles?.normal);
const paperStyle = computed(() => pageStyle(loaded.value?.styles?.page, currentSetup.value, normalLook.value));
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
function drop(i: number) {
  if (untracked()) return;
  const next = blocks.value.filter((_, j) => j !== i);
  change(next.length ? next : [{ text: '', locked: false }]);
  focus(Math.min(i, blocks.value.length - 1));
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
  const look = adding.value === 'Link' ? { link: value } : { footnote: value };
  void closeAnnotation(() => mark(look));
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
const showPagesButton = useTemplateRef<InstanceType<typeof ToolButton>>('showPagesButton');
function showPages(on: boolean) {
  const wasOpen = pages.value;
  pages.value = on;
  if (on) panel.value = false;
  else if (wasOpen) {
    void nextTick(() => {
      (showPagesButton.value?.$el as HTMLButtonElement | undefined)?.focus();
    });
  }
}
function find() {
  rail.value = true;
  void nextTick(() => shell.value?.querySelector<HTMLInputElement>('input[type=search]')?.focus());
}
function tableFocus(i: number) {
  if (!draft.value.trim()) index.value = i;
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
const menus = wordMenus(editor, {
  file: !!props.file,
  pending,
  rail,
  pages,
  panel,
  canInsert,
  canSetPaper,
  canWriteLetters,
  save,
  close,
  find,
  showPages,
  toggleReview,
  quiet,
  setPaper: () => (settingPaper.value = true),
  picture: insertPicture,
  table: insertTable,
  note: openAnnotation,
  contents,
  letters: () => (letters.value = true),
  older,
  sendTo: () => sendTo.value?.start(),
  remind: () => void sendTo.value?.remindMe(),
  resolveAll: (accept) => change(blocks.value.map((b) => (b.before !== undefined ? resolve(b, accept) : b))),
});
function toggleReview() {
  panel.value = pages.value || !panel.value;
  pages.value = false;
}
</script>
<template>
  <section ref="shell" class="writer" :class="{ quiet }" data-studio="document" aria-label="Word copy" @keydown="keys">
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
            <ToolButton name="Indent less" icon="indent-less" :disabled="!canFormat" @click="indent(-1)" />
            <ToolButton name="Indent more" icon="indent-more" :disabled="!canFormat" @click="indent(1)" />
            <ToolButton name="Clear formatting" icon="clear-format" :disabled="!canFormat" @click="clear" />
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
          <ToolGroup :rank="1" :line="false">
            <ToolButton name="Find and replace" icon="search" combo="Mod+F" @click="find" />
            <ToolButton
              ref="showPagesButton"
              name="Show pages"
              hint="Preview the current PDF layout"
              icon="book"
              :on="pages"
              :disabled="!ready"
              @click="showPages(!pages)"
            />
          </ToolGroup>
          <ToolGroup :line="false">
            <select v-model="mode" aria-label="Writing mode">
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
              class="btn quiet"
              title="Changes and comments"
              :aria-label="'Review (' + remarks + ')'"
              :aria-pressed="panel && !pages"
              @click="toggleReview"
            >
              <AppIcon name="note" :size="18" /><span class="wide">Review</span> ({{ remarks }})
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
      <OutlinePanel v-if="rail && !quiet" :editor="editor" />
      <div ref="canvas" class="canvas scroll">
        <article
          ref="page"
          :class="['paper-sheet', { several }]"
          :style="[paperStyle, { zoom: zoom / 100 }]"
          @copy="clipboard"
          @cut="clipboard"
          @mousedown="drag.down"
          @mousemove="drag.move"
          @mouseup="drag.up"
        >
          <header
            v-if="currentSetup?.header"
            class="paper-header"
            aria-label="Document header"
            title="Double-click to change"
            @dblclick="settingPaper = canSetPaper"
          >
            {{ currentSetup.header }}
          </header>
          <p v-if="!loaded" class="paper-status">
            {{ busy ? 'Opening the copy…' : 'Return to the preview to read this document.' }}
          </p>
          <div
            v-for="(b, i) of blocks"
            :key="keyOf[i]"
            class="block"
            :class="{
              heading: b.heading,
              'heading-fallback': b.heading && !paraLookOf(b).sizePt && !b.format?.size,
              proposed: b.before !== undefined,
              multiselected: !exact && span && span.start !== span.end && i >= span.start && i <= span.end,
            }"
            :style="b.table || b.picture || b.contents ? undefined : blockStyle(b, paraLookOf(b))"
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
              :active="index === i"
              @select="tableFocus(i)"
              @change="(next, typed) => (typed ? typeInto(i, next, typed.before, typed.after, typed.place) : replace(i, next))"
            />
            <WordPicture
              v-else-if="b.picture"
              :picture="b.picture"
              :data-at="i"
              :disabled="busy"
              @change="
                (picture, typed) =>
                  typed ? typeInto(i, { ...b, picture }, typed.before, typed.after, typed.place) : replace(i, { ...b, picture })
              "
            />
            <ContentsList
              v-else-if="b.contents"
              :block="b"
              :blocks="blocks"
              :data-at="i"
              :disabled="busy"
              @select="tableFocus(i)"
              @change="(next) => replace(i, next)"
              @go="goTo"
              @remove="drop(i)"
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
              v-else-if="index === i && !b.runs?.length && !several"
              :data-at="i"
              :readonly="busy"
              :value="b.text"
              :style="display(b, paraLookOf(b))"
              :dir="fromRight(b, paraLookOf(b)) ? 'rtl' : 'ltr'"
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
          <div
            v-if="currentSetup?.footer || currentSetup?.numbers"
            class="paper-footer"
            aria-label="Document footer"
            title="Double-click to change"
            @dblclick="settingPaper = canSetPaper"
          >
            <span>{{ currentSetup?.footer }}</span>
            <span v-if="currentSetup?.numbers" class="paper-page-num">1</span>
          </div>
        </article>
      </div>
      <WordPages
        v-if="pages && loaded && !quiet"
        :blocks="blocks"
        :file="file"
        :comments="loaded.comments"
        :revision="loaded.revision"
        @close="showPages(false)"
      />
      <ReviewMargin v-if="panel && !pages && !quiet" :editor="editor" />
    </div>
    <StatusBar v-model:zoom="zoom" :fit="fitWidth">
      <button
        v-if="pagesIn.count.value"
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
    <ModalDialog v-if="available && loaded" title="Recover unsaved changes?" @close="resume">
      <p>An earlier editing session left a copy on this computer. The original stays unchanged.</p>
      <div class="row">
        <button class="btn" @click="discard">Discard changes</button
        ><button class="btn primary" @click="resume">Recover changes</button>
      </div>
    </ModalDialog>
    <ModalDialog v-if="adding" :title="adding" @close="closeAnnotation()">
      <form class="annotation" @submit.prevent="annotate">
        <label
          >{{ adding === 'Link' ? 'Web or email address' : 'Footnote text'
          }}<input
            class="input"
            v-model="annotation"
            :maxlength="adding === 'Link' ? 2048 : 800"
            :placeholder="adding === 'Link' ? 'https://…' : 'Write a note'"
            :aria-invalid="!validAnnotation"
            :aria-describedby="
              !validAnnotation ? 'word-annotation-error' : adding === 'Link' ? 'word-annotation-hint' : undefined
            "
        /></label>
        <p v-if="!validAnnotation" id="word-annotation-error" role="alert">
          Use https://, http:// or mailto: without sign-in details.
        </p>
        <p v-else-if="adding === 'Link'" id="word-annotation-hint">The address is saved in the copy. Nothing is opened.</p>
        <div class="row">
          <button type="button" class="btn" @click="closeAnnotation()">Cancel</button
          ><button type="submit" class="btn primary" :disabled="!validAnnotation">
            {{ annotation.trim() ? 'Apply' : 'Remove' }}
          </button>
        </div>
      </form>
    </ModalDialog>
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
@container (max-width: 720px) {
  .wide {
    display: none;
  }
}
.marker {
  position: absolute;
  inset-inline-end: 100%;
  top: 0;
  padding: 2px 0 0;
  padding-inline-end: 6px;
  font-variant-numeric: tabular-nums;
}
.footnote {
  padding: 4px 2px;
  color: #4a5568;
  border-top: 1px solid #d4dce3;
  overflow-wrap: anywhere;
}
.quiet :deep(.commands),
.quiet :deep(.menu) {
  display: none;
}
/* All lines of a longer selection get one colour, also the one the browser marks by itself. */
.several :deep(::selection) {
  background: transparent;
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
  text-align: start;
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
    padding: 10px;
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
.break {
  border-top: 1px dashed #94a3b8;
  font-size: 11px;
  color: #5c6675;
  margin: 14px 0;
}
</style>
