<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue';
import { small } from './small';
/** The first picture of a note, loaded when it comes into view. */
const props = defineProps<{ of: string }>();
const box = useTemplateRef<HTMLElement>('box'),
  shown = ref('');
let watcher: IntersectionObserver | undefined;
onMounted(() => {
  if (typeof IntersectionObserver === 'undefined') return;
  watcher = new IntersectionObserver((seen) => {
    if (!seen.some((e) => e.isIntersecting)) return;
    watcher?.disconnect();
    void small(props.of).then((data) => (shown.value = data));
  });
  watcher.observe(box.value!);
});
onBeforeUnmount(() => watcher?.disconnect());
</script>
<template>
  <span ref="box" class="small-picture" aria-hidden="true"><img v-if="shown" :src="shown" alt="" /></span>
</template>
<style scoped>
.small-picture {
  width: 48px;
  height: 48px;
  overflow: hidden;
  border-radius: 6px;
  background: var(--sunken);
}
img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}
</style>
