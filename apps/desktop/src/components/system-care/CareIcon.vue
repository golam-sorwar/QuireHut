<script setup lang="ts">
import { computed } from 'vue';
const props = defineProps<{ name: string }>();
const icons = import.meta.glob<string>('../../assets/system-care/*.{png,webp}', { eager: true, import: 'default' });
const src = computed(() => {
  const path = '../../assets/system-care/' + props.name;
  return icons[path + '.webp'] ?? icons[path + '.png'];
});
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
