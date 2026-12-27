<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ColourMenu from '@/components/work/ColourMenu.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import { label as keys } from '@/lib/shortcuts';
import type { Appearance } from './layout';
import { heading } from './layout';
import type { Block } from './review';
import { alignItems, fonts, shades, spacingItems, textStyles, type Formatting } from './formatting';
const props = defineProps<{ block: Block; disabled: boolean }>();
const emit = defineEmits<{ change: [block: Block]; apply: [updates: Appearance] }>();
const look = computed(() => props.block.format ?? {});
const names = computed(() => [...new Set([...fonts, ...(look.value.font ? [look.value.font] : [])])]);
const palette = shades.map(([, name, colour]) => [name, colour] as const);
const highlight = computed(() => shades.find(([id]) => id === look.value.highlight)?.[2]);
function apply(updates: Appearance) {
  if (!props.disabled) emit('apply', updates);
}
function mark(colour: string) {
  apply({ highlight: shades.find(([, , shade]) => shade === colour)?.[0] });
}
function resize(n: number) {
  apply({ size: Number.isFinite(n) ? Math.min(96, Math.max(6, Math.round(n))) : undefined });
}
const formatting = computed<Formatting>(() => ({
  block: props.block,
  disabled: props.disabled,
  apply,
  change: (block) => emit('change', block),
}));
const side = computed(
  () =>
    (({ center: 'align-centre', right: 'align-right', both: 'align-justify' }) as const)[
      look.value.align as 'center' | 'right' | 'both'
    ] ?? 'align-left',
);
</script>
<template>
  <select
    class="style"
    aria-label="Paragraph style"
    title="Paragraph style"
    :value="block.heading ?? 0"
    :disabled="disabled"
    @change="emit('change', heading(block, Number(($event.target as HTMLSelectElement).value)))"
  >
    <option value="0">Normal</option>
    <option v-for="i in 6" :key="i" :value="i">Heading {{ i }}</option>
  </select>
  <select
    aria-label="Font"
    title="Font"
    :value="look.font ?? ''"
    :disabled="disabled"
    @change="apply({ font: ($event.target as HTMLSelectElement).value || undefined })"
  >
    <option value="">Font</option>
    <option v-for="name of names" :key="name" :value="name">{{ name }}</option>
  </select>
  <input
    class="points"
    type="number"
    min="6"
    max="96"
    step="1"
    :disabled="disabled"
    aria-label="Font size"
    title="Size in points"
    :value="look.size ?? ''"
    placeholder="pt"
    @change="resize(($event.target as HTMLInputElement).valueAsNumber)"
  />
  <span class="separator" />
  <button
    v-for="[key, name, combo] in textStyles"
    :key="key"
    class="btn quiet"
    :title="`${name} (${keys(combo)})`"
    :aria-label="name"
    :aria-pressed="!!look[key]"
    :disabled="disabled"
    @click="apply({ [key]: !look[key] })"
  >
    <AppIcon :name="key" :size="18" />
  </button>
  <ColourMenu
    label="Text colour"
    icon="text-colour"
    none="Automatic"
    :value="look.color ? '#' + look.color : '#000000'"
    :disabled="disabled"
    @pick="apply({ color: $event.slice(1) || undefined })"
  />
  <ColourMenu
    label="Highlight"
    icon="highlight"
    none="No highlight"
    :only="palette"
    :value="highlight"
    :disabled="disabled"
    @pick="mark"
  />
  <span class="separator" />
  <DropMenu label="Alignment" :icon="side" :disabled="disabled" :items="alignItems(formatting)" />
  <DropMenu label="Line spacing" icon="line-space" :disabled="disabled" :items="spacingItems(formatting)" />
</template>
<style scoped>
select,
.points {
  background: transparent;
  color: inherit;
  width: 85px;
  height: 31px;
  border: none;
  padding: 0 3px;
  border-radius: 6px;
  flex: none;
  font: 13px var(--font);
}
.style {
  width: 98px;
}
.points {
  width: 47px;
}
select:hover,
.points:hover {
  background: var(--panel);
}
select:disabled,
.points:disabled {
  opacity: 0.45;
}
.btn.quiet {
  padding: 4px 6px;
  border-color: transparent;
}
</style>
