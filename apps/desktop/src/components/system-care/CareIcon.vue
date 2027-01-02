<script setup lang="ts">
import { computed } from 'vue';
const props = defineProps<{ name: string }>();
const icons = import.meta.glob<string>('../../assets/system-care/*.webp', { eager: true, import: 'default' });
const src = computed(() => icons['../../assets/system-care/' + props.name + '.webp']);
</script>
<template>
  <img :src="src" class="care-object" alt="" aria-hidden="true" draggable="false" />
</template>
<style scoped>
.care-object {
  display: block;
  object-fit: contain;
  aspect-ratio: 1;
  pointer-events: none;
  user-select: none;
  flex: none;
}
</style>
