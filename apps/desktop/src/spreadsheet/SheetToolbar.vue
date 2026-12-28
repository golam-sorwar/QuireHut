<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ColourMenu from '@/components/work/ColourMenu.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import { label as keys } from '@/lib/shortcuts';
import {
  alignItems,
  currency,
  decimals,
  fonts,
  functionItems,
  hintOf,
  homeCurrency,
  iconOf,
  nameOf,
  numberItems,
  percent,
  placeItems,
  textStyles,
  type CommandId,
  type Formatting,
  type Handlers,
} from './commands';
import type { Style } from './edit';
const props = defineProps<{ commands: Handlers; formatting?: Formatting; painting?: boolean }>();
const emit = defineEmits<{ paint: [] }>();
const home = homeCurrency();
const has = (...ids: CommandId[]) => ids.filter((id) => props.commands[id]);
const first = computed(() => has('undo', 'redo', 'print'));
const data = computed(() => has('chart', 'filter', 'summary', 'find'));
const work = computed(() => has('clean', 'compare'));
const names = computed(() => {
  const now = props.formatting?.look.font;
  return now && !fonts.includes(now) ? [now, ...fonts] : fonts;
});
const size = computed(() => props.formatting?.look.size ?? 11);
function resize(n: number) {
  if (Number.isFinite(n)) props.formatting?.apply({ size: Math.max(6, Math.min(96, Math.round(n))) });
}
// The names tests and screen readers use stay the short ones.
const short: Partial<Record<CommandId, string>> = { compare: 'Compare' };
const title = (id: CommandId) => short[id] ?? hintOf(id);
const side = computed(() => props.formatting?.look.align ?? 'left');
const place = computed(() => props.formatting?.look.valign ?? 'bottom');
const apply = (style: Style) => props.formatting?.apply(style);
</script>
<template>
  <ToolRow class="tools">
    <button
      v-for="id in first"
      :key="id"
      type="button"
      class="btn quiet"
      :title="title(id)"
      :aria-label="nameOf(id)"
      :disabled="commands[id]!.disabled"
      @click="commands[id]!.run()"
    >
      <AppIcon :name="iconOf(id)" :size="18" />
    </button>
    <button
      v-if="formatting"
      type="button"
      class="btn quiet"
      title="Copy this formatting to other cells"
      aria-label="Paint formatting"
      :aria-pressed="painting"
      :disabled="formatting.disabled"
      @click="emit('paint')"
    >
      <AppIcon name="roller" :size="18" />
    </button>
    <template v-if="formatting">
      <ToolGroup :rank="3">
        <button
          type="button"
          class="btn quiet glyph"
          title="Show as money"
          aria-label="Currency"
          :disabled="formatting.disabled"
          @click="apply(currency(home))"
        >
          {{ home }}
        </button>
        <button
          type="button"
          class="btn quiet"
          title="Show as a percentage"
          aria-label="Percent"
          :disabled="formatting.disabled"
          @click="apply(percent)"
        >
          <AppIcon name="percent" :size="18" />
        </button>
        <button
          type="button"
          class="btn quiet"
          title="Fewer decimals"
          aria-label="Fewer decimals"
          :disabled="formatting.disabled"
          @click="apply(decimals(formatting.look, formatting.text, -1))"
        >
          <AppIcon name="decimal-less" :size="18" />
        </button>
        <button
          type="button"
          class="btn quiet"
          title="More decimals"
          aria-label="More decimals"
          :disabled="formatting.disabled"
          @click="apply(decimals(formatting.look, formatting.text, 1))"
        >
          <AppIcon name="decimal-more" :size="18" />
        </button>
        <DropMenu label="Number format" :disabled="formatting.disabled" :items="numberItems(formatting)">
          <template #trigger><span class="glyph">123</span></template>
        </DropMenu>
      </ToolGroup>
      <ToolGroup :rank="1">
        <select
          class="font"
          aria-label="Font"
          title="Font"
          :disabled="formatting.disabled"
          :value="formatting.look.font ?? ''"
          @change="apply({ font: ($event.target as HTMLSelectElement).value })"
        >
          <option value="" disabled>Font</option>
          <option v-for="name in names" :key="name" :value="name">{{ name }}</option>
        </select>
        <button
          type="button"
          class="btn quiet"
          title="Smaller text"
          aria-label="Smaller text"
          :disabled="formatting.disabled || size <= 6"
          @click="resize(size - 1)"
        >
          <AppIcon name="minus" :size="18" />
        </button>
        <input
          class="size"
          type="number"
          min="6"
          max="96"
          step="1"
          aria-label="Font size"
          title="Font size in points"
          :disabled="formatting.disabled"
          :value="size"
          @change="resize(($event.target as HTMLInputElement).valueAsNumber)"
        />
        <button
          type="button"
          class="btn quiet"
          title="Larger text"
          aria-label="Larger text"
          :disabled="formatting.disabled || size >= 96"
          @click="resize(size + 1)"
        >
          <AppIcon name="plus" :size="18" />
        </button>
      </ToolGroup>
      <ToolGroup>
        <button
          v-for="[key, name, combo] in textStyles"
          :key="key"
          type="button"
          class="btn quiet"
          :title="combo ? `${name} (${keys(combo)})` : name"
          :aria-label="name"
          :aria-pressed="!!formatting.look[key]"
          :disabled="formatting.disabled"
          @click="apply({ [key]: !formatting.look[key] })"
        >
          <AppIcon :name="key" :size="18" />
        </button>
        <ColourMenu
          label="Text colour"
          icon="text-colour"
          none="Automatic"
          :value="formatting.look.colour ?? '#000000'"
          :disabled="formatting.disabled"
          @pick="apply({ colour: $event || 'auto' })"
        />
        <ColourMenu
          label="Fill colour"
          icon="fill-colour"
          none="No fill"
          :value="formatting.look.fill"
          :disabled="formatting.disabled"
          @pick="apply({ fill: $event || 'none' })"
        />
      </ToolGroup>
      <ToolGroup :rank="2" :line="false">
        <button
          type="button"
          class="btn quiet"
          title="Borders around each cell"
          aria-label="Borders"
          :aria-pressed="!!formatting.look.border"
          :disabled="formatting.disabled"
          @click="apply({ border: !formatting.look.border })"
        >
          <AppIcon name="borders" :size="18" />
        </button>
        <DropMenu
          v-if="commands.merge && commands.unmerge"
          label="Merge cells"
          icon="merge-cells"
          :disabled="commands.merge.disabled && commands.unmerge.disabled"
          :items="[
            { label: nameOf('merge'), icon: iconOf('merge'), ...commands.merge },
            { label: nameOf('unmerge'), icon: iconOf('unmerge'), ...commands.unmerge },
          ]"
        />
      </ToolGroup>
      <ToolGroup :rank="2">
        <DropMenu
          label="Align across"
          :icon="side === 'center' ? 'align-centre' : side === 'right' ? 'align-right' : 'align-left'"
          :disabled="formatting.disabled"
          :items="alignItems(formatting)"
        />
        <DropMenu
          label="Align up and down"
          :icon="place === 'center' ? 'place-middle' : place === 'top' ? 'place-top' : 'place-bottom'"
          :disabled="formatting.disabled"
          :items="placeItems(formatting)"
        />
        <button
          type="button"
          class="btn quiet"
          title="Wrap text"
          aria-label="Wrap text"
          :aria-pressed="!!formatting.look.wrap"
          :disabled="formatting.disabled"
          @click="apply({ wrap: !formatting.look.wrap })"
        >
          <AppIcon name="wrap-text" :size="18" />
        </button>
      </ToolGroup>
    </template>
    <span class="separator" />
    <DropMenu
      v-if="formatting"
      label="Functions"
      icon="sigma"
      :disabled="formatting.disabled"
      :items="functionItems(formatting)"
    />
    <button
      v-for="id in data"
      :key="id"
      type="button"
      class="btn quiet"
      :title="title(id)"
      :aria-label="nameOf(id)"
      :aria-pressed="commands[id]!.on"
      :disabled="commands[id]!.disabled"
      @click="commands[id]!.run()"
    >
      <AppIcon :name="iconOf(id)" :size="18" />
    </button>
    <ToolGroup :rank="4" :line="false">
      <button
        v-for="id in work"
        :key="id"
        type="button"
        class="btn quiet"
        :title="title(id)"
        :aria-label="short[id] ?? nameOf(id)"
        :aria-pressed="commands[id]!.on"
        :disabled="commands[id]!.disabled"
        @click="commands[id]!.run()"
      >
        <AppIcon :name="iconOf(id)" :size="18" />
      </button>
      <slot />
    </ToolGroup>
    <button
      v-for="id in has('back', 'original')"
      :key="id"
      type="button"
      class="btn"
      :disabled="commands[id]!.disabled"
      @click="commands[id]!.run()"
    >
      <AppIcon :name="iconOf(id)" :size="16" />{{ nameOf(id) }}
    </button>
  </ToolRow>
</template>
<style scoped>
/* What a slot brings shows its icon only. The tooltip has the name. */
.tools :deep(:is(.export-caption, .note-caption, .send span)) {
  display: none;
}
.glyph {
  font-size: var(--text-m);
  font-weight: 500;
}
.font {
  width: 96px;
}
</style>
