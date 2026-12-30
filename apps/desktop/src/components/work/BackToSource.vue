<script setup lang="ts">
import { computed, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { activeId, tabs } from '@/lib/store';
import { goBack, returns } from '@/lib/sendTo/route';
const back = computed(() => tabs.find((t) => t.id === returns.get(activeId.value)?.at(-1)?.id));
watch(
  () => tabs.map((t) => t.id),
  (ids) => {
    // A closed intermediate tab need not strand the last step of a longer journey.
    const open = new Set(ids);
    for (const [id, route] of returns) {
      const remaining = route.filter((step) => open.has(step.id));
      if (!open.has(id) || !remaining.length) returns.delete(id);
      else if (remaining.length !== route.length) returns.set(id, remaining);
    }
  },
  { immediate: true },
);
</script>
<template>
  <button
    v-if="back"
    class="btn quiet go-back"
    :aria-label="'Back to ' + back.title"
    :title="'Back to ' + back.title"
    @click="goBack"
  >
    <AppIcon name="left" :size="16" />Back
  </button>
</template>
<style scoped>
.go-back {
  flex: none;
  padding-inline: 8px;
  align-self: center;
  position: sticky;
  left: 0;
  background: var(--sunken);
  z-index: 1;
}
</style>
