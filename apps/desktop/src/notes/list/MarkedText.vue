<script setup lang="ts">
import { computed } from 'vue';
/** Words with every place marked that has what was searched for. */
const props = defineProps<{ text: string; query: string }>();
const parts = computed(() => {
  const want = props.query.trim();
  if (!want) return [props.text];
  return props.text.split(new RegExp('(' + want.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + ')', 'giu'));
});
</script>
<template>
  <template v-for="(part, i) in parts" :key="i"
    ><mark v-if="i % 2">{{ part }}</mark
    ><template v-else>{{ part }}</template></template
  >
</template>
<style scoped>
mark {
  background: color-mix(in srgb, var(--warn) 28%, transparent);
  color: inherit;
  border-radius: 3px;
}
</style>
