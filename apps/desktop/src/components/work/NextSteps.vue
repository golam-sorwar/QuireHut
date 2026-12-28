<script setup lang="ts">
import AppIcon from '@/components/AppIcon.vue';
import type { WorkAction } from './action';
defineProps<{ name: string; actions: readonly WorkAction[] }>();
</script>
<template>
  <section class="row" aria-label="Next steps">
    <p class="row" role="status">
      <AppIcon name="check" :size="20" />
      <strong class="selectable">{{ name }}</strong>
    </p>
    <button
      v-for="action in actions.slice(0, 3)"
      :key="action.label"
      class="btn"
      type="button"
      :disabled="action.disabled"
      @click="action.run()"
    >
      {{ action.label }}
    </button>
  </section>
</template>
<style scoped>
section {
  flex-wrap: wrap;
  background: var(--panel);
  border: 1px solid var(--line);
  padding: 12px 16px;
  border-radius: var(--r);
  overflow-wrap: anywhere;
}
p {
  flex: 1 1 180px;
}
svg {
  flex: none;
  color: var(--action);
}
button {
  font-size: 13px;
  white-space: normal;
  max-width: 100%;
}
</style>
