<script setup lang="ts">
import { computed, inject, onMounted, ref, watch } from 'vue';
import type { Block, BlockLook, Look } from './review';
import { directToLook, display, fontStack, fromRight, kernCss, lookCss, mergeLook } from './layout';
import { evened, lineCss } from './metrics';
import { scaleKey } from './rooms';
import { note, pieces, type Span } from './runs';
import { place, selection } from './selection';

const props = defineProps<{
  block: Block;
  index: number;
  active: boolean;
  disabled: boolean;
  blockLook?: BlockLook;
  normal?: Look;
  /** The sign before a line of a list. */
  mark?: string | undefined;
}>();
const emit = defineEmits<{ type: [text: string]; range: [value: Span]; choose: [event: MouseEvent] }>();
const line = ref<HTMLElement>();
const composing = ref(false);
const scale = inject(scaleKey, undefined);
const baseLook = computed(() => mergeLook(props.normal, props.blockLook?.para));
function selected() {
  if (!line.value || composing.value || !props.active) return;
  const value = selection(line.value, props.index);
  if (value) emit('range', value);
  return value;
}
function draw() {
  const el = line.value;
  if (!el || composing.value) return;
  const current = el === el.ownerDocument.activeElement && props.active ? selection(el, props.index) : undefined;
  // The words set the height of a line, and not the paragraph around them, as in Word and in the PDF.
  const base = directToLook(props.block.format);
  let number = 0;
  const spans = pieces(props.block).map((piece) => {
    const span = document.createElement('span');
    span.textContent = piece.text;
    const runBase = piece.origin !== undefined ? props.blockLook?.runs?.[piece.origin] : undefined;
    const style = runBase
      ? lookCss(mergeLook(runBase, directToLook(piece.format)), 'inline')
      : display({ text: '', locked: false, format: piece.format });
    Object.assign(span.style, style);
    const letters = mergeLook(mergeLook(mergeLook(baseLook.value, base), runBase), directToLook(piece.format));
    // Imported runs also carry the old paragraph spacing. Only the paragraph sets it.
    if (base.lineHeight) letters.lineHeight = base.lineHeight;
    const height = lineCss(letters, fontStack(letters.font ?? 'Calibri'));
    if (height) span.style.lineHeight = height;
    const more = scale && evened(letters, fontStack(letters.font ?? 'Calibri'), scale.value);
    if (more) span.style.letterSpacing = `calc(${letters.spacingPt ?? 0}pt + ${more}px)`;
    if (letters.kernPt !== undefined) Object.assign(span.style, kernCss(letters));
    if (piece.link) {
      span.classList.add('linked');
      span.title = piece.link;
    }
    if (note(piece)) {
      span.dataset.note = String(++number);
      span.title = `${piece.endnote ? 'Endnote' : 'Footnote'}: ${note(piece)}`;
    }
    return span;
  });
  const next = document.createElement('div');
  next.append(...spans);
  // Nothing after the last break has no line of its own on screen.
  if (!props.block.text || props.block.text.endsWith('\n')) next.append(document.createElement('br'));
  // The keyboard has already put a letter in its place. Drawing it again would lay out all pages once more.
  const same = next.innerHTML === el.innerHTML;
  if (!same) el.replaceChildren(...next.childNodes);
  const height =
    props.block.text && spans[0]?.style.lineHeight ? '0' : ((display(props.block, baseLook.value).lineHeight as string) ?? '');
  if (el.style.lineHeight !== height) el.style.lineHeight = height;
  if (current && !same) place(el, current.from, current.to);
}
onMounted(draw);
watch(() => [props.block, props.active, props.blockLook, props.normal, scale?.value] as const, draw, { flush: 'post' });
function input() {
  if (composing.value || !line.value) return;
  selected();
  emit('type', line.value.textContent ?? '');
}
</script>
<template>
  <div
    ref="line"
    :dir="fromRight(block, blockLook?.para) ? 'rtl' : 'ltr'"
    :class="['para', { editing: active }]"
    :data-at="index"
    :data-mark="mark"
    :data-hint="active && !block.text ? 'Write here…' : undefined"
    :role="active ? 'textbox' : 'button'"
    :aria-multiline="active || undefined"
    :contenteditable="active ? 'true' : 'false'"
    @beforeinput="disabled && $event.preventDefault()"
    :aria-disabled="disabled"
    :aria-label="(active ? 'Paragraph ' : 'Edit paragraph ') + (index + 1)"
    :style="display(block, baseLook)"
    tabindex="0"
    spellcheck="true"
    @input="input"
    @compositionstart="composing = true"
    @compositionend="
      composing = false;
      input();
    "
    @mouseup="selected"
    @keyup="selected"
    @focus="selected"
    @drop.prevent
    @click="active ? selected() : emit('choose', $event)"
    @keydown="
      !active &&
      ($event.key === 'Enter' || $event.key === ' ') &&
      ($event.preventDefault(), $event.stopPropagation(), line?.click())
    "
  />
</template>
<style scoped>
.para :deep(.linked) {
  color: #0563c1;
  text-decoration: underline;
  text-underline-offset: 2px;
}
.para :deep([data-note])::after {
  content: attr(data-note);
  color: #0563c1;
  vertical-align: super;
  font-size: 0.72em;
}
.para {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  /* A press finds its place in the words before the paragraph is open for writing. */
  user-select: text;
}
.para:focus {
  outline: none;
}
/* Before it is open for writing there is no cursor that shows where the keyboard is. */
.para:focus-visible:not(.editing) {
  outline: 2px solid #0563c1;
  outline-offset: 2px;
}
/* It stands in the line, so that both go to the next page together. */
.para[data-mark]::before {
  content: attr(data-mark);
  position: absolute;
  width: 15pt;
  margin-inline-start: -15pt;
  text-indent: 0;
  line-height: 1;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
.para[data-hint]::after {
  content: attr(data-hint);
  position: absolute;
  inset-block-start: 0;
  line-height: inherit;
  color: #5c6675;
  pointer-events: none;
}
.editing {
  caret-color: #0563c1;
  cursor: text;
}
</style>
