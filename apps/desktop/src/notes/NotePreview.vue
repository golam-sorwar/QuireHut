<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import { type Desk, keyOf } from '@/lib/markdown/desk';
import { build, places, type Shows } from '@/lib/markdown/preview';
import { tickTasks } from './write/ticks';
import '@/markdown/reading.css';
import { picture } from './pictures';
import { Figures } from '@/lib/markdown/figures';

const props = defineProps<{ desk: Desk }>();
const body = useTemplateRef<HTMLElement>('body');
const error = ref(false);
const more = ref(false);
const emit = defineEmits<{ edit: [] }>();
const external = ref(false);
const localOnly = () => {
  external.value = true;
};
const figures = new Figures(
  props.desk,
  { allow: localOnly, relink: localOnly, data: localOnly, show: () => emit('edit') },
  () => {},
);
onBeforeUnmount(() => {
  figures.tidy(true);
  figures.forget();
});
const shows: Shows = {
  picture,
  formula: figures.formula,
  drawing: figures.drawing,
  contents() {},
  note(label) {
    return label;
  },
};
let from = 0;
/** Shows everything anew that was shown, with the focus on the same box. */
async function again(box: number) {
  const most = from;
  from = 0;
  body.value!.replaceChildren();
  do await show();
  while (from < most && more.value && !error.value);
  body.value?.querySelectorAll('input')[box]?.focus();
}
async function show() {
  error.value = false;
  more.value = false;
  const d = props.desk;
  try {
    await d.flush();
    const count = Math.min(80, d.parts.length - from);
    if (!count) return;
    await d.look(from, count);
    if (!body.value) return;
    const batch = document.createDocumentFragment();
    for (const part of d.parts.slice(from, from + count)) {
      const piece = d.pieces.get(keyOf(part));
      if (!piece) throw new Error();
      const node = build(piece, shows);
      // A tick changes one character, so the remaining offsets are stable, unless a task that repeats gets its next date.
      for (const row of node.querySelectorAll('li.task')) {
        const check = row.querySelector<HTMLInputElement>(':scope > input');
        const offset = places.get(row)?.[0];
        if (!check || offset === undefined) continue;
        const at = part[3] + offset;
        check.disabled = false;
        check.setAttribute('aria-label', row.textContent?.trim() || 'Checklist item');
        check.onchange = () => {
          const change = tickTasks(d.lines, at);
          if (!change || !d.edit(change)) check.checked = !check.checked;
          else if (change.edits.length > 1) void again([...body.value!.querySelectorAll('input')].indexOf(check));
        };
      }
      // Plain URLs remain text. Never follow a link out of a notebook.
      for (const a of node.querySelectorAll('a')) a.replaceWith(...a.childNodes);
      batch.append(node);
    }
    body.value.append(batch);
    from += count;
    more.value = from < d.parts.length;
  } catch {
    error.value = true;
  }
}
onMounted(show);
</script>
<template>
  <div class="live scroll" aria-label="Note preview" tabindex="0">
    <p v-if="external" role="status">Open this file in Markdown Studio to choose external drawing data.</p>
    <div ref="body" />
    <p v-if="!desk.lines.length" class="muted">Write something to see it here.</p>
    <NoticeLine
      v-if="error"
      tone="failed"
      message="The preview could not open. You can still edit the note."
      :action="{ label: 'Try again', run: show }"
    />
    <button v-if="more" class="btn" @click="show">Show more</button>
  </div>
</template>
<style scoped>
.live {
  flex: none;
  min-height: 0;
  overflow: visible;
  padding: 14px 24px 6px;
  font-size: 15px;
  line-height: 1.6;
}
.live :deep(img) {
  max-width: 100%;
  height: auto;
}
.live :deep(li.task) {
  margin-block: 10px;
}
.live :deep(li.task > input[type='checkbox']) {
  width: 19px;
  height: 19px;
  vertical-align: middle;
  accent-color: var(--action);
  cursor: pointer;
}
.live :deep(li.task:has(> input:checked)) {
  color: var(--muted);
  text-decoration: line-through;
}
@media (prefers-reduced-motion: no-preference) {
  .live :deep(li.task > input:checked) {
    animation: checked 0.18s ease-out;
  }
}
@keyframes checked {
  from {
    transform: scale(0.75);
  }
  to {
    transform: scale(1);
  }
}
</style>
