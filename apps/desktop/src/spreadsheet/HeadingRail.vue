<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { STEP, type Group, type Rail } from './groups';
/** The lines and buttons of the groups in the heading of one row or column. The keyboard uses the commands. */
const props = defineProps<{ rail: Rail; rows: boolean; name: (line: number) => string; still?: boolean }>();
const emit = defineEmits<{ fold: [group: Group] }>();
const words = (g: Group) =>
  `${g.folded ? 'Show' : 'Fold'} ${props.rows ? 'rows' : 'columns'} ${props.name(g.first)} to ${props.name(g.last)}`;
// The rows have one column for each level. The columns keep the height of their heading.
const place = (level: number) => (props.rows ? { left: (level - 1) * STEP + 'px' } : { top: (level - 1) * 3 + 'px' });
const buttons = computed(() => [...props.rail.buttons].sort((a, b) => a.level - b.level));
</script>
<template>
  <i v-for="level in rail.lines" :key="level" class="line" :class="{ rows }" :style="place(level)" />
  <button
    v-for="g in buttons"
    :key="g.level + '-' + g.first"
    type="button"
    class="fold"
    :class="{ rows }"
    tabindex="-1"
    :style="rows ? place(g.level) : {}"
    :disabled="still"
    :aria-expanded="!g.folded"
    :aria-label="words(g)"
    :title="words(g)"
    @pointerdown.stop.prevent
    @dblclick.stop
    @click.stop="emit('fold', g)"
  >
    <AppIcon :name="g.folded ? 'plus' : 'minus'" :size="12" />
  </button>
</template>
<style scoped>
.line {
  position: absolute;
  left: 0;
  right: 0;
  height: 2px;
  background: currentColor;
  opacity: 0.6;
}
.line.rows {
  right: auto;
  top: 0;
  bottom: 0;
  width: 2px;
  height: auto;
  margin-left: 8px;
}
.fold {
  display: grid;
  flex: none;
  place-items: center;
  width: 16px;
  height: 16px;
  padding: 0;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line-strong);
  border-radius: 4px;
  cursor: pointer;
}
.fold.rows {
  position: absolute;
  top: 50%;
  margin: -8px 0 0 2px;
}
.fold:hover:not(:disabled) {
  background: var(--tint);
}
</style>
