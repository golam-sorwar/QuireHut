<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { Appearance } from './layout';
import { heading } from './layout';
import type { Block } from './review';
const props = defineProps<{ block: Block; disabled: boolean }>();
const emit = defineEmits<{ change: [block: Block] }>();
const look = computed(() => props.block.format ?? {});
const functions = [
  ['bold', 'Bold'],
  ['italic', 'Italic'],
  ['underline', 'Underline'],
] as const;
const fonts = computed(() => [
  ...new Set([
    'Arial',
    'Calibri',
    'Cambria',
    'Courier New',
    'Georgia',
    'Inter',
    'Times New Roman',
    'Verdana',
    ...(look.value.font ? [look.value.font] : []),
  ]),
]);
const more = ref(false);
function apply(updates: Appearance) {
  if (!props.disabled) emit('change', { ...props.block, format: { ...look.value, ...updates } });
}
defineExpose({ open: () => (more.value = true) });
</script>
<template>
  <select
    class="style"
    aria-label="Paragraph style"
    :value="block.heading ?? 0"
    :disabled="disabled"
    @change="emit('change', heading(block, Number(($event.target as HTMLSelectElement).value)))"
  >
    <option value="0">Normal</option>
    <option v-for="i in 6" :key="i" :value="i">Heading {{ i }}</option>
  </select>
  <select
    aria-label="Font"
    :value="look.font ?? ''"
    :disabled="disabled"
    @change="apply({ font: ($event.target as HTMLSelectElement).value || undefined })"
  >
    <option value="">Font</option>
    <option v-for="name of fonts" :key="name" :value="name">{{ name }}</option>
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
    @change="
      apply({
        size: ($event.target as HTMLInputElement).value
          ? Math.min(96, Math.max(6, Math.round(Number(($event.target as HTMLInputElement).value))))
          : undefined,
      })
    "
  />
  <span class="separator" />
  <button
    v-for="[key, name] in functions"
    :key="key"
    class="btn quiet"
    :title="name + ' for this paragraph'"
    :aria-label="name"
    :aria-pressed="!!look[key]"
    :disabled="disabled"
    @click="apply({ [key]: !look[key] })"
  >
    <AppIcon :name="key" :size="18" />
  </button>
  <button
    class="btn quiet"
    title="Highlight paragraph"
    aria-label="Highlight"
    :aria-pressed="!!look.highlight && look.highlight !== 'none'"
    :disabled="disabled"
    @click="apply({ highlight: look.highlight && look.highlight !== 'none' ? undefined : 'yellow' })"
  >
    <AppIcon name="highlight" :size="18" />
  </button>
  <button
    class="btn quiet"
    title="Colour, alignment and spacing"
    aria-label="More formatting"
    :disabled="disabled"
    @click="more = true"
  >
    <AppIcon name="brush" :size="18" />
  </button>
  <button
    class="btn quiet"
    title="Page break before this paragraph"
    aria-label="Page break before"
    :disabled="disabled"
    :aria-pressed="!!look.pageBreak"
    @click="apply({ pageBreak: !look.pageBreak })"
  >
    <AppIcon name="page" :size="18" />
  </button>
  <Teleport to="body"
    ><ModalDialog v-if="more" title="Format paragraph" @close="more = false">
      <div class="choices">
        <label
          >Text colour<input
            type="color"
            :value="'#' + (look.color ?? '19233c')"
            @change="apply({ color: ($event.target as HTMLInputElement).value.slice(1) })"
        /></label>
        <label
          >Highlight<select
            class="input"
            :value="look.highlight ?? ''"
            @change="apply({ highlight: ($event.target as HTMLSelectElement).value || undefined })"
          >
            <option value="">None</option>
            <option v-for="shade of ['yellow', 'green', 'cyan', 'magenta', 'lightGray']" :key="shade">{{ shade }}</option>
          </select></label
        >
        <label
          >Alignment<select
            class="input"
            :value="look.align ?? ''"
            @change="apply({ align: (($event.target as HTMLSelectElement).value || undefined) as Appearance['align'] })"
          >
            <option value="">Use style</option>
            <option value="left">Left</option>
            <option value="center">Centre</option>
            <option value="right">Right</option>
            <option value="both">Justified</option>
          </select></label
        >
        <label
          >Line spacing<select
            class="input"
            :value="look.spacing ?? ''"
            @change="apply({ spacing: Number(($event.target as HTMLSelectElement).value) || undefined })"
          >
            <option value="">Use style</option>
            <option value="240">Single</option>
            <option value="276">1.15</option>
            <option value="360">1.5</option>
            <option value="480">Double</option>
          </select></label
        >
        <p class="muted">Changes apply to this whole paragraph. Use Undo to step back.</p>
        <div class="row">
          <button class="btn" @click="emit('change', { ...block, format: undefined })">Clear direct formatting</button
          ><button class="btn primary" @click="more = false">Done</button>
        </div>
      </div></ModalDialog
    ></Teleport
  >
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
.btn.quiet {
  padding: 4px 6px;
  border-color: transparent;
}
.choices {
  display: grid;
  gap: 12px;
}
.choices label {
  display: grid;
  grid-template-columns: 125px 1fr;
  align-items: center;
}
.choices select {
  width: 100%;
  border: 1px solid var(--line-strong);
}
</style>
