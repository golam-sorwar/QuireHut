<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, useId, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';

const props = defineProps<{ title: string }>();
const emit = defineEmits<{ close: [] }>();
const panel = ref<HTMLElement>(),
  close = ref<HTMLButtonElement>();
const id = useId();
let opener: HTMLElement | null;

function enter() {
  const current = document.activeElement;
  if (current instanceof HTMLElement && current !== document.body && !panel.value?.contains(current)) opener = current;
  close.value?.focus();
}
function escape(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing) return;
  event.preventDefault();
  event.stopPropagation();
  emit('close');
}
onMounted(enter);
watch(() => props.title, enter, { flush: 'post' });
onBeforeUnmount(() => {
  if (document.activeElement !== document.body && !panel.value?.contains(document.activeElement)) return;
  if (opener?.isConnected) opener.focus();
});
</script>

<template>
  <aside ref="panel" :aria-labelledby="id" @keydown.esc="escape">
    <header class="row">
      <h2 :id="id" class="grow">{{ title }}</h2>
      <button
        type="button"
        ref="close"
        class="icon-btn"
        :aria-label="'Close ' + title"
        :title="'Close ' + title"
        @click="emit('close')"
      >
        <AppIcon name="close" />
      </button>
    </header>
    <div :key="title" class="scroll"><slot /></div>
  </aside>
</template>
<style scoped>
aside {
  display: flex;
  flex-direction: column;
  min-height: 0;
  width: min(320px, 100%);
  min-width: 0;
  margin-left: auto;
  border-left: 1px solid var(--line);
  background: var(--panel);
  overflow-wrap: anywhere;
}
header {
  padding: 12px 12px 12px 16px;
  border-bottom: 1px solid var(--line);
}
.scroll {
  padding: 16px;
}
@media (max-width: 1024px) {
  aside {
    width: min(280px, 100%);
  }
}
</style>
