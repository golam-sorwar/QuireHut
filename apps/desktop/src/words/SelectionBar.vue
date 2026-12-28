<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { useVisible } from '@/lib/shortcuts';
import type { WordEditor } from './editor';
import { textStyles } from './formatting';

/** A few tools beside selected words. It waits until the mouse is let go, so it is never in the way of selecting. */
const props = defineProps<{ editor: WordEditor; page?: HTMLElement; comments: boolean }>();
const emit = defineEmits<{ link: []; comment: [] }>();
const { span, activeFormat, mark, canFormat } = props.editor;
const visible = useVisible();
const bar = useTemplateRef<HTMLElement>('bar'),
  on = ref(false),
  spot = ref({ left: '0px', top: '0px' });
let held = false,
  pointer: { x: number; y: number } | undefined;
function box(): DOMRect | undefined {
  const s = span.value!;
  const first = props.page?.querySelector<HTMLElement>('[data-at="' + s.start + '"]');
  const sel = document.getSelection();
  if (first && !(first instanceof HTMLTextAreaElement) && s.start === s.end && sel?.rangeCount && !sel.isCollapsed) {
    const rect = sel.getRangeAt(0).getBoundingClientRect?.();
    if (rect?.width) return rect;
  }
  const rect = first?.getBoundingClientRect();
  // A plain paragraph does not say where its letters are, so the bar keeps to the place of the mouse.
  if (rect && pointer && pointer.y >= rect.top - 4 && pointer.y <= rect.bottom + 4)
    return new DOMRect(pointer.x, Math.max(rect.top, pointer.y - 12), 0, 24);
  return rect;
}
async function show() {
  const s = span.value;
  on.value =
    !held && canFormat.value && !!s && (s.start !== s.end || s.from !== s.to) && !!document.activeElement?.closest('[data-at]');
  if (!on.value) return;
  await nextTick();
  const r = box(),
    el = bar.value;
  if (!r || !el) return;
  const above = r.top - el.offsetHeight - 8;
  spot.value = {
    left: Math.max(8, Math.min(r.left + r.width / 2 - el.offsetWidth / 2, window.innerWidth - el.offsetWidth - 8)) + 'px',
    top: (above > 8 ? above : r.bottom + 8) + 'px',
  };
}
function down(e: PointerEvent) {
  if (bar.value?.contains(e.target as Node)) return;
  held = true;
  on.value = false;
}
function up(e: PointerEvent) {
  if (!held) return;
  held = false;
  pointer = { x: e.clientX, y: e.clientY };
  // The browser settles the selection after the button is let go.
  setTimeout(() => void show());
}
const away = () => (on.value = false);
watch(span, () => {
  if (!held) void show();
});
onMounted(() => {
  document.addEventListener('pointerdown', down, true);
  document.addEventListener('pointerup', up, true);
  document.addEventListener('scroll', away, true);
});
onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', down, true);
  document.removeEventListener('pointerup', up, true);
  document.removeEventListener('scroll', away, true);
});
</script>
<template>
  <Teleport to="body">
    <div
      v-if="on && visible"
      ref="bar"
      class="selection-bar"
      role="group"
      aria-label="Selected text"
      :style="spot"
      @mousedown.prevent
    >
      <button
        v-for="[key, name] of textStyles"
        :key="key"
        type="button"
        class="btn quiet"
        :title="name"
        :aria-label="'Selection: ' + name"
        :aria-pressed="!!activeFormat?.format?.[key]"
        @click="mark({ [key]: !activeFormat?.format?.[key] })"
      >
        <AppIcon :name="key" :size="18" />
      </button>
      <button
        type="button"
        class="btn quiet"
        title="Highlight"
        aria-label="Selection: Highlight"
        :aria-pressed="!!activeFormat?.format?.highlight"
        @click="mark({ highlight: activeFormat?.format?.highlight ? undefined : 'yellow' })"
      >
        <AppIcon name="highlight" :size="18" />
      </button>
      <button type="button" class="btn quiet" title="Link" aria-label="Selection: Link" @click="emit('link')">
        <AppIcon name="link" :size="18" />
      </button>
      <button
        v-if="comments"
        type="button"
        class="btn quiet"
        title="Comment"
        aria-label="Selection: Comment"
        @click="emit('comment')"
      >
        <AppIcon name="note" :size="18" />
      </button>
    </div>
  </Teleport>
</template>
<style scoped>
.selection-bar {
  position: fixed;
  z-index: 60;
  display: flex;
  gap: 4px;
  padding: 4px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--panel);
  color: var(--ink);
  box-shadow: var(--shadow-3);
}
.selection-bar .btn {
  width: 32px;
  height: 32px;
  padding: 0;
  justify-content: center;
}
</style>
