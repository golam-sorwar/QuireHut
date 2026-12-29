<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ColourMenu from '@/components/work/ColourMenu.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import { label as keys } from '@/lib/shortcuts';
import type { Appearance } from './layout';
import type { Block } from './review';
import { alignItems, fonts, gapItems, shades, spacingItems, styleItems, textStyles, type Formatting } from './formatting';
const props = defineProps<{
  block: Block;
  disabled: boolean;
  /** The tools work on a header or footer, which has no styles or lines of its own. */ edge?: boolean;
}>();
const emit = defineEmits<{ change: [level: number]; apply: [updates: Appearance] }>();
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
  change: (level) => emit('change', level),
}));
const side = computed(
  () =>
    (({ center: 'align-centre', right: 'align-right', both: 'align-justify' }) as const)[
      look.value.align as 'center' | 'right' | 'both'
    ] ?? 'align-left',
);
</script>
<template>
  <ToolGroup>
    <DropMenu label="Paragraph style" :disabled="disabled || edge" :items="styleItems(formatting)">
      <template #trigger
        ><span class="style">{{ block.heading ? 'Heading ' + block.heading : 'Normal' }}</span></template
      >
    </DropMenu>
  </ToolGroup>
  <ToolGroup :rank="1" :line="false">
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
  </ToolGroup>
  <ToolGroup>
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
    <button
      class="btn quiet"
      title="Strikethrough"
      aria-label="Strikethrough"
      :aria-pressed="!!look.strike"
      :disabled="disabled"
      @click="apply({ strike: look.strike ? undefined : true })"
    >
      <AppIcon name="strike" :size="18" />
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
  </ToolGroup>
  <ToolGroup :rank="2">
    <DropMenu label="Alignment" :icon="side" :disabled="disabled || edge" :items="alignItems(formatting)" />
    <DropMenu
      label="Line spacing"
      icon="line-space"
      :disabled="disabled || edge"
      :items="[...spacingItems(formatting), ...gapItems(formatting)]"
    />
  </ToolGroup>
</template>
<style scoped>
select {
  width: 85px;
}
.style {
  width: 72px;
  text-align: left;
}
input::placeholder {
  color: var(--muted);
  opacity: 1;
}
</style>
