<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { copyText } from '@/lib/clipboard';
import { notify } from '@/lib/store';
import type { WritingSelection } from '@/lib/writing';
const props = defineProps<{ x: number; y: number; selection: WritingSelection }>();
const emit = defineEmits<{ close: [restoreFocus: boolean]; rewrite: [] }>();
const menu = useTemplateRef<HTMLDivElement>('menu');
const x = ref(props.x),
  y = ref(props.y);
function dismiss() {
  emit('close', false);
}
function outside(e: PointerEvent) {
  if (!menu.value?.contains(e.target as Node)) dismiss();
}
function choose(step: number) {
  const buttons = Array.from(menu.value?.querySelectorAll('button') ?? []);
  const index = buttons.findIndex((b) => b === document.activeElement);
  buttons[(index + step + buttons.length) % buttons.length]?.focus();
}
onMounted(() => {
  const rect = menu.value!.getBoundingClientRect();
  x.value = Math.max(8, Math.min(x.value, window.innerWidth - rect.width - 8));
  y.value = Math.max(8, Math.min(y.value, window.innerHeight - rect.height - 8));
  menu.value?.querySelector('button')?.focus({ preventScroll: true });
  document.addEventListener('pointerdown', outside, true);
  window.addEventListener('blur', dismiss);
  window.addEventListener('resize', dismiss);
});
onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', outside, true);
  window.removeEventListener('blur', dismiss);
  window.removeEventListener('resize', dismiss);
});
watch(
  () => props.selection.current(),
  (current) => {
    if (!current) dismiss();
  },
);
function copy() {
  if (!props.selection.current()) return dismiss();
  emit('close', true);
  void copyText(props.selection.text)
    .catch(() => false)
    .then((ok) => {
      if (!ok) notify('Could not copy the selection', 'Use the system Copy command instead.', 'error');
    });
}
</script>
<template>
  <div
    ref="menu"
    class="selection-menu"
    role="menu"
    aria-label="Selected text"
    :style="{ left: x + 'px', top: y + 'px' }"
    @keydown.esc.stop.prevent="emit('close', true)"
    @keydown.tab.stop="emit('close', true)"
    @keydown.down.prevent="choose(1)"
    @keydown.up.prevent="choose(-1)"
  >
    <button role="menuitem" type="button" class="btn quiet" @click="emit('rewrite')">
      <AppIcon name="pen" :size="16" />Rewrite selection…
    </button>
    <button role="menuitem" type="button" class="btn quiet" @click="copy"><AppIcon name="copy" :size="16" />Copy</button>
    <span class="hint">Shift + right-click for system options</span>
  </div>
</template>
<style scoped>
.selection-menu {
  position: fixed;
  z-index: 45;
  display: grid;
  max-width: calc(100vw - 16px);
  max-height: calc(100vh - 16px);
  overflow: auto;
  background: var(--raised);
  border: 1px solid var(--line);
  border-radius: var(--r);
  padding: 6px;
  box-shadow: var(--shadow-2);
}
.btn {
  justify-content: flex-start;
}
.hint {
  padding: 5px 12px;
}
</style>
