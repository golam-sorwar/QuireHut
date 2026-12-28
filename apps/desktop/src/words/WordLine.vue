<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import type { Block, BlockLook, Look } from './review';
import { directToLook, display, fromRight, lookCss, mergeLook } from './layout';
import { pieces, type Span } from './runs';
import { place, selection } from './selection';

const props = defineProps<{
  block: Block;
  index: number;
  active: boolean;
  disabled: boolean;
  blockLook?: BlockLook;
  normal?: Look;
}>();
const emit = defineEmits<{ type: [text: string]; range: [value: Span]; choose: [event: MouseEvent] }>();
const line = ref<HTMLElement>();
const composing = ref(false);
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
  const spans = pieces(props.block).map((piece) => {
    const span = document.createElement('span');
    span.textContent = piece.text;
    const runBase = piece.origin !== undefined ? props.blockLook?.runs?.[piece.origin] : undefined;
    const style = runBase
      ? lookCss(mergeLook(runBase, directToLook(piece.format)), 'inline')
      : display({ text: '', locked: false, format: piece.format });
    Object.assign(span.style, style);
    if (piece.link) {
      span.classList.add('linked');
      span.title = piece.link;
    }
    if (piece.footnote) {
      span.dataset.note = '*';
      span.title = piece.footnote;
    }
    return span;
  });
  el.replaceChildren(...spans);
  if (current) place(el, current.from, current.to);
}
onMounted(draw);
watch(() => [props.block, props.active, props.blockLook, props.normal] as const, draw, { flush: 'post' });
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
/* A press finds its place in the words before the paragraph is open for writing. */
.para {
  user-select: text;
}
.editing {
  caret-color: #0563c1;
  cursor: text;
}
</style>
