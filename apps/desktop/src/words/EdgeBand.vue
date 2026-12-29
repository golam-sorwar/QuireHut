<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import type { MenuEntry } from '@/components/work/action';
import {
  fields,
  lettersIn,
  MOST_LETTERS,
  MOST_LINES,
  newPicture,
  pictureSizes,
  readPieces,
  sides,
  sized,
  type Field,
  type Part,
  type Side,
} from './edges';
import { display, lookCss } from './layout';
import { words } from './clean';
import { emptyLine } from './paper';
import type { Edge, EdgeKind, Look } from './review';
import type { Piece } from './runs';
import { place, selection } from './selection';

/** A header or a footer, on the page where it is printed. */
const props = defineProps<{
  part: Part;
  edge?: Edge | undefined;
  open: boolean;
  disabled: boolean;
  /** The kinds of pages that have one of their own here, and the one that is shown. */
  kinds: EdgeKind[];
  kind: EdgeKind;
  section: number;
  sections: number;
  /** Goes on with the header of the section before. */
  follows: boolean;
  normal?: Look | undefined;
  /** What the fields say on the page that is shown. */
  sample: (field: string) => string | undefined;
  /** Only there to be measured. */
  copy?: boolean;
}>();
const emit = defineEmits<{
  open: [];
  done: [];
  kind: [kind: EdgeKind];
  /** `typed` joins letters that belong to one step of undo. */
  change: [edge: Edge, typed: boolean];
  insert: [field: Field];
  picture: [];
  numbers: [];
  choice: [name: 'firstPage' | 'evenPages' | 'follows', on: boolean];
  remove: [];
  at: [place: { line: number; side: Side; from: number; to: number }];
}>();
const name = computed(() => (props.part === 'headers' ? 'Header' : 'Footer'));
const lines = computed(() => (props.edge?.lines.length ? props.edge.lines : props.open ? [emptyLine()] : []));
const at = ref<{ line: number; side: Side }>({ line: 0, side: 'left' });
const box = ref<HTMLElement>();
const composing = ref(false);
const kindNames = computed<Record<EdgeKind, string>>(() => ({
  first: 'First page',
  usual: props.kinds.includes('even') ? 'Odd pages' : props.kinds.includes('first') ? 'Other pages' : 'All pages',
  even: 'Even pages',
}));
const zoneOf = (line: number, side: Side) =>
  box.value?.querySelector<HTMLElement>(`[data-line="${line}"][data-side="${side}"]`) ?? undefined;
function draw(el: HTMLElement, pieces: readonly Piece[]) {
  if (composing.value) return;
  const active = el === document.activeElement ? selection(el, 0) : undefined;
  el.replaceChildren(
    ...pieces.map((piece, i) => {
      const span = document.createElement('span');
      span.dataset.piece = String(i);
      span.textContent = (piece.field && props.sample(piece.field)) || piece.text;
      if (piece.picture) {
        const image = document.createElement('img');
        image.src = 'data:image/png;base64,' + piece.picture.data;
        image.width = piece.picture.width;
        image.alt = piece.picture.description || 'Picture';
        // The letters stay, so that places in the line are the same with and without it.
        const letters = document.createElement('span');
        letters.className = 'letters';
        letters.textContent = piece.text;
        span.replaceChildren(image, letters);
      }
      Object.assign(span.style, display({ text: '', locked: false, format: piece.format }));
      if (piece.field) {
        span.contentEditable = 'false';
        span.className = 'worked-out';
        span.title = fields[piece.field as Field] ?? (piece.field === 'picture' ? 'Picture' : 'Kept as it is in the file');
      }
      return span;
    }),
  );
  if (active) place(el, active.from, active.to);
}
function drawAll() {
  for (const el of box.value?.querySelectorAll<HTMLElement>('[data-side]') ?? [])
    draw(el, lines.value[+el.dataset.line!]?.[el.dataset.side as Side] ?? []);
}
onMounted(drawAll);
watch([lines, () => props.sample, () => props.open], drawAll, { flush: 'post' });
function put(line: number, side: Side, pieces: Piece[], typed: boolean) {
  const next = lines.value.map((l, i) => (i === line ? { ...l, [side]: pieces } : l));
  const edge: Edge = { rule: false, kept: false, ...props.edge, lines: next };
  if (lettersIn(edge) > MOST_LETTERS) return drawAll();
  emit('change', edge, typed);
}
function input(e: Event) {
  if (composing.value) return;
  const el = e.target as HTMLElement,
    line = +el.dataset.line!,
    side = el.dataset.side as Side;
  put(line, side, readPieces(el, lines.value[line]?.[side] ?? []), true);
}
function tell(e: Event) {
  const el = (e.target as HTMLElement).closest<HTMLElement>('[data-side]');
  if (!el || !props.open) return;
  at.value = { line: +el.dataset.line!, side: el.dataset.side as Side };
  const s = selection(el, 0);
  emit('at', { ...at.value, from: s?.from ?? 0, to: s?.to ?? 0 });
}
function go(line: number, side: Side, end = true) {
  void nextTick(() => {
    const el = zoneOf(line, side);
    if (!el) return;
    el.focus();
    const to = end ? el.textContent!.length : 0;
    place(el, to, to);
  });
}
function addLine() {
  if (lines.value.length >= MOST_LINES) return;
  const next = lines.value.slice();
  next.splice(at.value.line + 1, 0, emptyLine());
  emit('change', { rule: false, kept: false, ...props.edge, lines: next }, false);
  go(at.value.line + 1, at.value.side);
}
function keys(e: KeyboardEvent) {
  if (e.isComposing) return;
  const el = e.target as HTMLElement;
  if (e.key === 'Escape') emit('done');
  else if (e.key === 'Enter') addLine();
  else if (e.key === 'Backspace' && !el.textContent && lines.value.length > 1) {
    const line = at.value.line;
    if (sides.some((s) => lines.value[line]![s].length)) return;
    emit('change', { ...props.edge!, lines: lines.value.filter((_, i) => i !== line) }, false);
    go(Math.max(0, line - 1), at.value.side);
  } else {
    // Undo and the keys for bold and the like work here as they do in the text.
    if (e.key !== 'Tab' && !((e.ctrlKey || e.metaKey) && /^[ziyub]$/i.test(e.key))) e.stopPropagation();
    return;
  }
  e.preventDefault();
  e.stopPropagation();
}
function paste(e: ClipboardEvent) {
  e.preventDefault();
  const text = words(e.clipboardData?.getData('text/plain') ?? '').replace(/\s+/g, ' ');
  if (text) document.execCommand('insertText', false, text);
}
watch(
  () => [props.open, props.kind, props.section] as const,
  ([open]) => {
    if (!open || props.edge?.kept) return;
    const filled = lines.value.findIndex((l) => sides.some((s) => l[s].length));
    const line = Math.max(0, filled),
      side = sides.find((s) => lines.value[line]?.[s].length) ?? 'left';
    go(line, side);
  },
  { immediate: true },
);
const insertItems = computed<MenuEntry[]>(() => [
  { label: 'Picture or logo…', icon: 'image', disabled: props.edge?.kept, run: () => emit('picture') },
  ...Object.entries(fields).map(([id, label]) => ({
    label,
    icon: ({ page: 'hash', pages: 'hash', date: 'calendar', title: 'heading', file: 'doc', author: 'pen' } as const)[id as Field],
    disabled: props.edge?.kept,
    run: () => {
      emit('insert', id as Field);
      go(at.value.line, at.value.side);
    },
  })),
]);
const chosen = computed(() => newPicture(lines.value[at.value.line]?.[at.value.side]));
const optionItems = computed<MenuEntry[]>(() => [
  {
    label: 'Different first page',
    checked: props.kinds.includes('first'),
    run: () => emit('choice', 'firstPage', !props.kinds.includes('first')),
  },
  {
    label: 'Different odd and even pages',
    checked: props.kinds.includes('even'),
    run: () => emit('choice', 'evenPages', !props.kinds.includes('even')),
  },
  ...(props.section > 1
    ? [{ label: 'Same as the section before', checked: props.follows, run: () => emit('choice', 'follows', !props.follows) }]
    : []),
  {
    label: props.part === 'headers' ? 'Line below' : 'Line above',
    checked: !!props.edge?.rule,
    disabled: !!props.edge?.kept,
    divide: true,
    run: () => emit('change', { kept: false, lines: [], ...props.edge, rule: !props.edge?.rule }, false),
  },
  {
    label: 'Add a line of text',
    icon: 'plus',
    disabled: !!props.edge?.kept || lines.value.length >= MOST_LINES,
    run: addLine,
  },
  ...pictureSizes.map(([label, width], i) => ({
    label: label + ' picture',
    divide: !i,
    checked: chosen.value?.picture?.width === width,
    disabled: !chosen.value,
    run: () => {
      const { line, side } = at.value;
      put(line, side, sized(lines.value[line]![side], chosen.value!, width), false);
    },
  })),
  { label: 'Page numbers…', icon: 'hash', divide: true, run: () => emit('numbers') },
]);
const base = computed(() => lookCss(props.normal ?? {}, 'inline'));
defineExpose({ go });
</script>
<template>
  <div
    ref="box"
    :class="['edge', part, { open, ruled: edge?.rule, empty: !copy && !open && !edge?.lines.length && !edge?.kept }]"
    :role="copy ? undefined : 'group'"
    :aria-label="copy ? undefined : name"
    :title="open || copy ? undefined : 'Double-click to write the ' + name.toLowerCase()"
    @dblclick="!open && !disabled && emit('open')"
    @keydown="open && keys($event)"
  >
    <div v-if="open" class="bar" @mousedown.prevent>
      <strong>{{ name }}{{ sections > 1 ? ', section ' + section : '' }}</strong>
      <select
        v-if="kinds.length > 1"
        class="select"
        aria-label="Pages"
        :value="kind"
        @mousedown.stop
        @change="emit('kind', ($event.target as HTMLSelectElement).value as EdgeKind)"
      >
        <option v-for="k in kinds" :key="k" :value="k">{{ kindNames[k] }}</option>
      </select>
      <DropMenu label="Insert into the page edge" :items="insertItems" :disabled="disabled || !!edge?.kept">
        <template #trigger><AppIcon name="plus" :size="16" />Insert</template>
      </DropMenu>
      <DropMenu label="Header and footer options" :items="optionItems" :disabled="disabled">
        <template #trigger><AppIcon name="sliders" :size="16" />Options</template>
      </DropMenu>
      <button
        type="button"
        class="btn quiet"
        :disabled="disabled || !edge"
        :aria-label="'Remove ' + name.toLowerCase()"
        :title="'Remove ' + name.toLowerCase()"
        @click="emit('remove')"
      >
        <AppIcon name="trash" :size="16" />
      </button>
      <button type="button" class="btn quiet" @click="emit('done')"><AppIcon name="check" :size="16" />Done</button>
    </div>
    <div v-if="edge?.kept" class="kept">
      {{ edge.shown || 'Picture or table' }}
      <small v-if="open">This {{ name.toLowerCase() }} has a table or a picture. It stays as it is in the file.</small>
    </div>
    <template v-else>
      <div v-for="(line, i) in lines" :key="i" class="line" :style="base">
        <template v-for="side in sides" :key="side">
          <div
            v-if="open || line[side].length"
            :class="['zone', side]"
            :data-line="i"
            :data-side="side"
            :contenteditable="open && !disabled ? 'true' : 'false'"
            :role="open ? 'textbox' : undefined"
            :aria-label="open ? `${name}, ${side}${lines.length > 1 ? ', line ' + (i + 1) : ''}` : undefined"
            :data-hint="open && !line[side].length ? side[0]!.toUpperCase() + side.slice(1) : undefined"
            spellcheck="true"
            @input="input"
            @compositionstart="composing = true"
            @compositionend="
              composing = false;
              input($event);
            "
            @focus="tell"
            @mouseup="tell"
            @keyup="tell"
            @paste="paste"
            @drop.prevent
          />
        </template>
      </div>
    </template>
  </div>
</template>
<style scoped>
.edge {
  position: relative;
  display: flex;
  flex-direction: column;
  color: #4a5568;
  overflow-wrap: anywhere;
}
.footers {
  justify-content: flex-end;
}
/* Use the whole margin for double-clicks, even when the edge offset fills it on Narrow pages. */
.edge.empty {
  position: absolute;
  inset: 0;
  cursor: text;
}
.empty:hover {
  background: repeating-linear-gradient(-45deg, transparent 0 7px, rgb(5 99 193 / 5%) 7px 8px);
}
.line {
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  gap: 8pt;
  min-height: 1.2em;
}
.left {
  grid-column: 1;
}
.middle {
  grid-column: 2;
  text-align: center;
}
.right {
  grid-column: 3;
  text-align: right;
}
.line:not(:has(.middle, .right)) .left,
.line:not(:has(.middle, .left)) .right,
.line:not(:has(.left, .right)) .middle {
  grid-column: 1 / -1;
}
.headers.ruled {
  border-bottom: 1px solid currentcolor;
}
.footers.ruled {
  border-top: 1px solid currentcolor;
}
.open {
  color: #1a1d24;
  outline: 1px dashed #0563c1;
  outline-offset: 4px;
}
.open .line {
  grid-template-columns: 1fr 1fr 1fr;
}
.zone {
  min-width: 0;
  min-height: 1.2em;
  white-space: pre-wrap;
}
.open .zone {
  background: rgb(5 99 193 / 5%);
  caret-color: #0563c1;
  cursor: text;
}
.zone[data-hint]:empty::before {
  content: attr(data-hint);
  color: #5c6675;
  pointer-events: none;
}
.open .zone :deep(.worked-out) {
  background: rgb(5 99 193 / 14%);
  border-radius: 2px;
}
.zone :deep(img) {
  /* It stands in the line like a letter and follows its side. */
  display: inline;
  max-width: 100%;
  vertical-align: bottom;
}
.zone :deep(.letters) {
  font-size: 0;
}
.kept small {
  display: block;
  color: #4a5568;
  font-size: 9pt;
}
.bar {
  position: absolute;
  z-index: 3;
  inset-inline-start: -4px;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px 8px;
  font-family: var(--font);
  font-size: 13px;
  white-space: nowrap;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  box-shadow: var(--shadow-2);
}
/* In the empty margin, so that it covers no words. */
.bar .select {
  flex: none;
  width: auto;
}
.headers .bar {
  bottom: calc(100% + 5px);
}
.footers .bar {
  top: calc(100% + 5px);
}
</style>
