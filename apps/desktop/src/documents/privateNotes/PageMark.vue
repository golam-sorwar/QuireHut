<script setup lang="ts">
import { computed, inject } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { editorKey } from '@/lib/editor';
import { marksFor } from './marks';

const props = defineProps<{ page: number }>();
const editor = inject(editorKey)!;
const marks = marksFor(editor);
const marked = computed(() => marks.places.value.some((item) => item.page === props.page && item.note));
const label = computed(() => 'Show private notes on page ' + (editor.info.value.pages[props.page]?.label || props.page + 1));
</script>
<template>
  <button
    v-if="marked"
    type="button"
    class="page-note"
    :aria-label="label"
    :title="label"
    @pointerdown.stop
    @click.stop="marks.open?.(page)"
  >
    <AppIcon name="bookmark" :size="16" />
  </button>
</template>
<style scoped>
.page-note {
  position: absolute;
  right: -18px;
  top: 12px;
  width: 18px;
  height: 32px;
  display: grid;
  place-items: center;
  border: 1px solid var(--tint-ink);
  border-left: 0;
  border-radius: 0 6px 6px 0;
  color: var(--tint-ink);
  background: var(--tint);
  z-index: 2;
}
.page-note:hover {
  background: var(--panel);
}
@media print {
  .page-note {
    display: none;
  }
}
</style>
