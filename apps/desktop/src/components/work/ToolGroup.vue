<script setup lang="ts">
import { inject, onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue';
import { toolRow } from './tools';
/** Tools that belong together. Without a rank they never leave the row. */
const props = withDefaults(defineProps<{ rank?: number; line?: boolean }>(), { rank: 0, line: true });
const box = useTemplateRef<HTMLElement>('box'),
  shown = ref(true);
const row = inject(toolRow, undefined);
let width = 0;
let remove: (() => void) | undefined;
onMounted(() => {
  remove = row?.add({
    // A selection can add the transfer controls to a group that was already folded.
    get rank() {
      return props.rank && box.value?.querySelector('.send, .note-caption') ? 0 : props.rank;
    },
    shown,
    // A hidden group has no width of its own, and one in the open row has lost its line. The last one is kept.
    width: () => (width = (width && row.all.value ? 0 : box.value?.offsetWidth) || width),
  });
});
onBeforeUnmount(() => remove?.());
</script>
<template>
  <span v-show="shown || row?.all.value" ref="box" class="tool-group"
    ><span v-if="line" class="separator" aria-hidden="true" /><slot
  /></span>
</template>
<style scoped>
.tool-group {
  display: inline-flex;
  flex: none;
  flex-wrap: wrap;
  max-width: 100%;
  align-items: center;
  gap: 1px;
}
</style>
