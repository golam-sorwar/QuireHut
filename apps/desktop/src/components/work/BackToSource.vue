<script setup lang="ts">
import { computed, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { activeId, tabs } from '@/lib/store';
import { labels } from '@/lib/sendTo';
import { sent, takeBack } from '@/lib/sendTo/handOff';
import { arrivals, goBack, returns, waiting } from '@/lib/sendTo/route';
const back = computed(() => tabs.find((t) => t.id === returns.get(activeId.value)?.at(-1)?.id));
const arrived = computed(() => sent.get(activeId.value)?.record);
const undo = computed(() => {
  const record = arrived.value;
  return record && `Undo sending ${record.source.name} to ${labels[record.target]}`;
});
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
    for (const kept of [sent, arrivals]) for (const id of kept.keys()) if (!open.has(id)) kept.delete(id);
    if (waiting.value && !open.has(waiting.value.tab)) waiting.value = undefined;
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
  <button v-if="undo" class="btn quiet take-back" :aria-label="undo" :title="undo" @click="takeBack(activeId)">
    <AppIcon name="undo" :size="16" />Undo sending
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
.take-back {
  flex: none;
  padding-inline: 8px;
  align-self: center;
}
</style>
