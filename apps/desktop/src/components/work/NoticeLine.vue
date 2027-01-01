<script setup lang="ts">
import AppIcon from '@/components/AppIcon.vue';
import type { WorkAction } from './action';
defineProps<{ tone: 'info' | 'check' | 'failed'; message: string; action: WorkAction }>();
</script>
<template>
  <div class="row notice-line" :class="tone">
    <AppIcon :name="tone === 'info' ? 'info' : 'warning'" :size="20" />
    <p :role="tone === 'failed' ? 'alert' : 'status'">{{ message }}</p>
    <button type="button" class="btn" :disabled="action.disabled" @click="action.run()">{{ action.label }}</button>
    <slot />
  </div>
</template>
<style scoped>
.notice-line {
  flex-wrap: wrap;
  padding: 8px 12px;
  border-radius: var(--r);
  font-size: 13px;
  color: var(--tint-ink);
  background: var(--tint);
  overflow-wrap: anywhere;
}
.check {
  color: var(--warn);
  background: var(--warn-tint);
}
.failed {
  color: var(--danger);
  background: var(--danger-tint);
}
p {
  flex: 1 1 160px;
  min-width: 0;
}
button {
  color: var(--ink);
  white-space: normal;
  max-width: 100%;
  margin-left: auto;
}
</style>
