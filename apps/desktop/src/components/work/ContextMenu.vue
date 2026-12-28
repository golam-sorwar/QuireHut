<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, shallowRef, useTemplateRef } from 'vue';
import type { MenuEntry } from './action';
import { useDismiss } from './dismiss';
import MenuList from './MenuList.vue';
/** The right-click menu of every studio. Shift+F10 and the menu key open it at the focused item. */
defineProps<{ label: string }>();
const items = shallowRef<readonly MenuEntry[]>([]);
const panel = useTemplateRef<HTMLElement>('panel'),
  list = useTemplateRef<InstanceType<typeof MenuList>>('list');
const open = ref(false),
  place = ref({ left: '0px', top: '0px' });
const studio = ref<string>();
let owner: HTMLElement | null = null;
async function show(event: MouseEvent | KeyboardEvent, entries: readonly MenuEntry[]) {
  if (!entries.length) return;
  event.preventDefault();
  items.value = entries;
  owner = document.activeElement as HTMLElement | null;
  const anchor = (event.currentTarget as HTMLElement | null) ?? (event.target as HTMLElement | null);
  studio.value = anchor?.closest<HTMLElement>('[data-studio]')?.dataset.studio;
  let x = 'clientX' in event ? event.clientX : 0;
  let y = 'clientY' in event ? event.clientY : 0;
  if (!x && !y && anchor) {
    const from = anchor.getBoundingClientRect();
    x = from.left + 12;
    y = from.bottom;
  }
  place.value = { left: x + 'px', top: y + 'px' };
  open.value = true;
  await nextTick();
  const box = panel.value;
  if (!box) return;
  place.value = {
    left: Math.max(8, Math.min(x, window.innerWidth - box.offsetWidth - 8)) + 'px',
    top: Math.max(8, Math.min(y, window.innerHeight - box.offsetHeight - 8)) + 'px',
  };
  list.value?.focus();
}
function hide() {
  open.value = false;
}
function close() {
  hide();
  if (owner?.isConnected) owner.focus();
}
useDismiss(
  () => open.value,
  () => [panel.value],
  hide,
);
// What it belongs to moves with the window, so it would stand beside something else.
window.addEventListener('resize', hide);
onBeforeUnmount(() => window.removeEventListener('resize', hide));
defineExpose({ show });
</script>
<template>
  <Teleport to="body">
    <div
      v-if="open"
      ref="panel"
      class="context-menu"
      :data-studio="studio"
      :style="place"
      role="group"
      :aria-label="label"
      @contextmenu.prevent
      @keydown.esc.stop.prevent="close"
    >
      <MenuList ref="list" :items="items" @done="close" />
    </div>
  </Teleport>
</template>
<style scoped>
.context-menu {
  position: fixed;
  z-index: 60;
}
</style>
