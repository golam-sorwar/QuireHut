<script setup lang="ts">
import { computed } from 'vue';
import type { IconName } from '@/lib/icons';
import { label } from '@/lib/shortcuts';
import AppIcon from '@/components/AppIcon.vue';
/** A tool shown by its icon. The name and the shortcut are in its tooltip. */
const props = defineProps<{ name: string; icon: IconName; combo?: string; hint?: string; on?: boolean; disabled?: boolean }>();
const title = computed(() => (props.hint ?? props.name) + (props.combo ? ` (${label(props.combo)})` : ''));
</script>
<template>
  <button
    type="button"
    class="btn quiet tool"
    :title="title"
    :aria-label="name"
    :aria-pressed="on"
    :disabled="disabled"
    @mousedown.prevent
  >
    <AppIcon :name="icon" :size="18" /><slot />
  </button>
</template>
