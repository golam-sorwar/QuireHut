<script setup lang="ts">
import { computed } from 'vue';
import { duration } from '@/lib/capture';

const props = withDefaults(defineProps<{ ms: number; label?: string }>(), {
  label: 'Elapsed recording time',
});
const shown = computed(() => duration(props.ms));
</script>

<template>
  <span class="recording-time num" role="timer" :aria-label="label">{{ shown }}</span>
</template>

<style scoped>
.recording-time {
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
</style>
