<script setup lang="ts">
import AppIcon from '@/components/AppIcon.vue';
import type { IconName } from '@/lib/icons';

defineProps<{
  current: string;
  tag: string;
  counts: Record<string, number>;
  tags: { name: string; count: number }[];
}>();
const emit = defineEmits<{ pick: [of: string, tag?: string]; focus: [] }>();

const places: { id: string; label: string; icon: IconName }[] = [
  { id: 'all', label: 'All', icon: 'grid' },
  { id: 'pictures', label: 'Pictures', icon: 'image' },
  { id: 'videos', label: 'Videos', icon: 'video' },
  { id: 'scrolling', label: 'Scrolling', icon: 'layers' },
  { id: 'favourites', label: 'Favourites', icon: 'star' },
  { id: 'unsaved', label: 'Unsaved', icon: 'history' },
];

function focus() {
  const current = document.querySelector<HTMLButtonElement>('.capture-places button[aria-current="true"]');
  (current ?? document.querySelector<HTMLButtonElement>('.capture-places button'))?.focus();
}
defineExpose({ focus });
</script>

<template>
  <nav class="capture-places scroll" aria-label="Browse captures">
    <button
      v-for="place in places"
      :key="place.id"
      type="button"
      class="row"
      :aria-label="place.label"
      :aria-current="!tag && current === place.id ? 'true' : undefined"
      @click="emit('pick', place.id)"
    >
      <AppIcon :name="place.icon" :size="17" /><span class="clip grow">{{ place.label }}</span
      ><span class="num">{{ counts[place.id] ?? 0 }}</span>
    </button>
    <h3 class="muted">Tags</h3>
    <button
      v-for="item in tags"
      :key="item.name"
      type="button"
      class="row"
      :aria-label="item.name"
      :aria-current="tag === item.name ? 'true' : undefined"
      @click="emit('pick', 'all', item.name)"
    >
      <AppIcon name="tag" :size="17" /><span class="clip grow">{{ item.name }}</span
      ><span class="num">{{ item.count }}</span>
    </button>
    <p v-if="!tags.length" class="muted empty">No tags yet. Add one to a chosen capture.</p>
  </nav>
</template>

<style scoped>
.capture-places {
  padding: 16px 12px 12px;
  min-height: 0;
}
.capture-places button {
  width: 100%;
  padding: 8px;
  border-radius: var(--r-s);
  font-size: 13px;
  text-align: left;
}
.capture-places h3 {
  margin: 16px 8px 4px;
  font-size: 13px;
}
.capture-places button:hover {
  background: var(--sunken);
}
.capture-places button[aria-current='true'] {
  background: var(--light);
  color: var(--accent);
  font-weight: 600;
}
.empty {
  margin: 4px 8px;
  font-size: 12px;
  line-height: 1.45;
}
</style>
