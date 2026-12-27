<script setup lang="ts">
import { onMounted, ref, watch } from 'vue';
import type { Block } from './review';
import { display } from './layout';
import { pieces, type Span } from './runs';
import { place, selection } from './selection';

const props = defineProps<{ block: Block; index: number; active: boolean; disabled: boolean }>();
const emit = defineEmits<{ type: [text: string]; range: [value: Span]; choose: [event: MouseEvent] }>();
const line = ref<HTMLElement>();
const composing = ref(false);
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
    Object.assign(span.style, display({ text: '', locked: false, format: piece.format }));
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
watch(() => [props.block, props.active] as const, draw, { flush: 'post' });
function input() {
  if (composing.value || !line.value) return;
  selected();
  emit('type', line.value.textContent ?? '');
}
</script>
<template>
  <div
    ref="line"
    dir="auto"
    :class="['para', { editing: active }]"
    :data-at="index"
    :role="active ? 'textbox' : 'button'"
    :aria-multiline="active || undefined"
    :contenteditable="active && !disabled ? 'true' : 'false'"
    :aria-disabled="disabled"
    :aria-label="(active ? 'Paragraph ' : 'Edit paragraph ') + (index + 1)"
    :style="display(block)"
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
  color: var(--blue);
  text-decoration: underline;
  text-underline-offset: 2px;
}
.para :deep([data-note])::after {
  content: attr(data-note);
  color: var(--blue);
  vertical-align: super;
  font-size: 0.72em;
}
.editing {
  caret-color: var(--blue);
  cursor: text;
}
</style>
