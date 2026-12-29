<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { IconName } from '@/lib/icons';
import type { MenuEntry } from './action';
import { useDismiss } from './dismiss';
import MenuList from './MenuList.vue';
defineProps<{ label: string; icon?: IconName; disabled?: boolean; items?: readonly MenuEntry[]; plain?: boolean }>();
const emit = defineEmits<{ opened: []; closed: [] }>();
const trigger = useTemplateRef<HTMLButtonElement>('trigger'),
  panel = useTemplateRef<HTMLElement>('panel');
const studio = ref<string>();
const open = ref(false),
  place = ref({ left: '0px', top: '0px' });
async function show() {
  const from = trigger.value!.getBoundingClientRect();
  place.value = { left: from.left + 'px', top: from.bottom + 4 + 'px' };
  studio.value = trigger.value!.closest<HTMLElement>('[data-studio]')?.dataset.studio;
  open.value = true;
  emit('opened');
  window.addEventListener('resize', hide);
  await nextTick();
  const box = panel.value;
  if (!box) return;
  const left = Math.max(8, Math.min(from.left, window.innerWidth - box.offsetWidth - 8));
  const below = from.bottom + 4 + box.offsetHeight <= window.innerHeight - 8;
  const top = below ? from.bottom + 4 : Math.max(8, from.top - box.offsetHeight - 4);
  place.value = { left: left + 'px', top: top + 'px' };
  box.querySelector<HTMLElement>('button:not([disabled]),input:not([disabled])')?.focus();
}
function hide() {
  window.removeEventListener('resize', hide);
  if (!open.value) return;
  open.value = false;
  emit('closed');
}
function close() {
  hide();
  trigger.value?.focus();
}
useDismiss(
  () => open.value,
  () => [trigger.value, panel.value],
  hide,
);
onBeforeUnmount(hide);
</script>
<template>
  <button
    ref="trigger"
    type="button"
    class="btn quiet drop"
    :title="label"
    :aria-label="label"
    :aria-expanded="open"
    :disabled="disabled"
    @click="open ? close() : show()"
    @keydown.down.prevent="!open && show()"
  >
    <slot name="trigger"><AppIcon v-if="icon" :name="icon" :size="18" /></slot>
    <AppIcon v-if="!plain" name="chevron-down" :size="12" />
  </button>
  <Teleport to="body">
    <div
      v-if="open"
      ref="panel"
      class="drop-panel"
      :data-studio="studio"
      :style="place"
      role="group"
      :aria-label="label"
      @keydown.esc.stop.prevent="close"
    >
      <MenuList v-if="items" :items="items" @done="close" />
      <div v-else class="sheet"><slot :close="close" /></div>
    </div>
  </Teleport>
</template>
<style scoped>
.drop {
  gap: 1px;
}
.drop-panel {
  position: fixed;
  z-index: 60;
}
.sheet {
  padding: 12px;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
  box-shadow: var(--shadow-2);
  font-size: 13px;
}
</style>
