<script setup lang="ts">
import type { Picture } from './layout';
defineProps<{ picture: Picture; disabled: boolean }>();
const emit = defineEmits<{ change: [picture: Picture] }>();
</script>
<template>
  <figure tabindex="-1">
    <img :alt="picture.description" :src="'data:image/png;base64,' + picture.data" :width="picture.width" />
    <details>
      <summary>Picture options</summary>
      <label
        >Width in pixels<input
          type="range"
          min="48"
          max="600"
          step="8"
          :disabled="disabled"
          :value="picture.width"
          @change="emit('change', { ...picture, width: Number(($event.target as HTMLInputElement).value) })"
        />{{ picture.width }}</label
      >
      <label
        >Description<input
          class="input"
          type="text"
          maxlength="240"
          :disabled="disabled"
          :value="picture.description"
          @input="emit('change', { ...picture, description: ($event.target as HTMLInputElement).value })"
      /></label>
    </details>
  </figure>
</template>
<style scoped>
figure {
  margin: 12px 0;
}
img {
  max-width: 100%;
  height: auto;
}
summary {
  cursor: pointer;
  color: var(--blue);
}
label {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-block: 8px;
  flex-wrap: wrap;
}
</style>
