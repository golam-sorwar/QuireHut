<script setup lang="ts">
import { computed, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { activeId, tabs } from '@/lib/store';
import { goBack, returns } from '@/lib/sendTo/route';
const back = computed(() => tabs.find((t) => t.id === returns.get(activeId.value)?.id));
watch(
  () => tabs.map((t) => t.id),
  (ids) => {
    for (const [id, from] of returns) if (!ids.includes(id) || !ids.includes(from.id)) returns.delete(id);
  },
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
