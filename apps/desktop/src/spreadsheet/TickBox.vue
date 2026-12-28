<script setup lang="ts">
import AppIcon from '@/components/AppIcon.vue';
/** A yes or no in a cell. The keyboard uses it through the cell. */
defineProps<{ on: boolean; still?: boolean }>();
const emit = defineEmits<{ toggle: [] }>();
</script>
<template>
  <button
    type="button"
    role="checkbox"
    class="tick"
    tabindex="-1"
    :class="{ on }"
    :aria-checked="on"
    :aria-label="on ? 'Ticked' : 'Not ticked'"
    :disabled="still"
    @pointerdown.stop.prevent
    @dblclick.stop
    @click.stop="emit('toggle')"
  >
    <AppIcon v-if="on" name="check" :size="12" />
  </button>
</template>
<style scoped>
.tick {
  display: inline-grid;
  place-items: center;
  width: 16px;
  height: 16px;
  padding: 0;
  vertical-align: middle;
  color: var(--on-action);
  background: var(--panel);
  border: 1.5px solid var(--muted);
  border-radius: 4px;
}
.tick.on {
  background: var(--action);
  border-color: var(--action);
}
.tick:hover:not(:disabled) {
  border-color: var(--action);
}
.tick:disabled {
  opacity: 1;
}
</style>
