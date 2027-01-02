<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import { movable, type Item, type Layout } from '@/lib/imageLayers';
import AppIcon from './AppIcon.vue';

const props = defineProps<{
  rows: Item[];
  active?: Item;
  name: string;
  covered: number;
  expanded: boolean;
}>();
defineEmits<{
  select: [row: Item];
  edit: [row: Item, op: 'hidden' | 'locked' | 'duplicate' | 'up' | 'down'];
  toggle: [];
  covers: [];
  layout: [selection: Item[], operation: Layout];
}>();
const title = (row: Item) =>
  row.kind === 'picture'
    ? row.item.file.name
    : row.kind === 'shape'
      ? row.item.kind[0]!.toUpperCase() + row.item.kind.slice(1)
      : row.item.text.trim() || 'Empty text';
const multiple = ref(false);
const chosen = shallowRef(new Set<Item['item']>());
const selection = computed(() => props.rows.filter((r) => chosen.value.has(r.item)));
const tools = [
  ['align-x', 'Align centres vertically', 'edge-centre'],
  ['align-y', 'Align centres horizontally', 'edge-middle'],
  ['space-x', 'Space centres horizontally', 'spread-x'],
  ['space-y', 'Space centres vertically', 'spread-y'],
] as const;
function toggle(row: Item) {
  const next = new Set(chosen.value);
  if (next.has(row.item)) next.delete(row.item);
  else next.add(row.item);
  chosen.value = next;
}
watch(multiple, (enabled) => {
  chosen.value = new Set(
    enabled && props.active && movable(props.active.item) && !props.active.item.layer?.group ? [props.active.item] : [],
  );
});
watch(
  () => props.rows,
  () => {
    if (!multiple.value) return;
    // Undo replaces item references. Release stale selections and skip newly locked layers.
    if (props.rows.length < 2) multiple.value = false;
    chosen.value = new Set(selection.value.filter((r) => movable(r.item) && !r.item.layer?.group).map((r) => r.item));
  },
);
</script>
<template>
  <section class="layers" aria-label="Layers">
    <div class="row">
      <button type="button" class="heading grow" :aria-expanded="expanded" @click="$emit('toggle')">
        <AppIcon :name="expanded ? 'chevron-down' : 'chevron'" :size="14" />
        Layers <span class="muted num">{{ rows.length + 1 }}</span>
      </button>
      <button
        v-if="expanded && rows.length > 1"
        type="button"
        class="icon-btn"
        title="Select layers to arrange"
        aria-label="Select layers to arrange"
        :aria-pressed="multiple"
        @click="multiple = !multiple"
      >
        <AppIcon name="checklist" :size="16" />
      </button>
      <template v-if="active && expanded && !multiple">
        <button
          type="button"
          class="icon-btn"
          title="Move forward"
          aria-label="Move forward"
          :disabled="active.item.layer?.locked || active.item === rows[0]?.item"
          @click="$emit('edit', active, 'up')"
        >
          <AppIcon name="up" :size="15" />
        </button>
        <button
          type="button"
          class="icon-btn"
          title="Move backward"
          aria-label="Move backward"
          :disabled="active.item.layer?.locked || active.item === rows.at(-1)?.item"
          @click="$emit('edit', active, 'down')"
        >
          <AppIcon name="down" :size="15" />
        </button>
        <button
          type="button"
          class="icon-btn"
          title="Duplicate layer"
          aria-label="Duplicate layer"
          @click="$emit('edit', active, 'duplicate')"
        >
          <AppIcon name="copy" :size="15" />
        </button>
      </template>
    </div>
    <div v-if="expanded && multiple" class="row">
      <button
        type="button"
        class="link grow"
        :disabled="selection.length < 2"
        @click="
          $emit('layout', selection, 'group');
          multiple = false;
        "
      >
        Group ({{ selection.length }})
      </button>
      <button
        type="button"
        v-for="[operation, label, icon] in tools"
        :key="operation"
        class="icon-btn"
        :title="label"
        :aria-label="label"
        :disabled="selection.length < (operation.startsWith('space') ? 3 : 2)"
        @click="$emit('layout', selection, operation)"
      >
        <AppIcon :name="icon" :size="16" />
      </button>
    </div>
    <div v-if="expanded" class="scroll">
      <button v-if="covered" type="button" class="layer" @click="$emit('covers')">
        <AppIcon name="shield" :size="15" />Hidden areas ({{ covered }})
      </button>
      <div
        v-for="row in rows"
        :key="row.item.layer?.id ?? row.kind + row.index"
        class="layer"
        :class="{ selected: row.item === active?.item }"
      >
        <input
          v-if="multiple"
          type="checkbox"
          :aria-label="'Select ' + title(row)"
          :checked="chosen.has(row.item)"
          :disabled="!movable(row.item) || !!row.item.layer?.group"
          @change="toggle(row)"
        />
        <button
          v-else
          type="button"
          class="icon-btn"
          :aria-label="(row.item.layer?.hidden ? 'Show ' : 'Hide ') + title(row)"
          :title="row.item.layer?.hidden ? 'Show layer' : 'Hide layer'"
          @click="$emit('edit', row, 'hidden')"
        >
          <AppIcon v-if="row.item.layer?.hidden" name="hide" :size="16" />
          <svg
            v-else
            width="16"
            height="16"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.7"
            aria-hidden="true"
          >
            <path d="M2 12Q12 -3 22 12Q12 27 2 12Z" />
            <circle cx="12" cy="12" r="3" />
          </svg>
        </button>
        <button
          type="button"
          class="pick grow"
          :class="{ muted: row.item.layer?.hidden }"
          :aria-pressed="row.item === active?.item"
          :title="title(row)"
          @click="$emit('select', row)"
        >
          <AppIcon :name="row.kind === 'picture' ? 'image' : row.kind === 'text' ? 'text' : 'rect'" :size="15" />
          <span class="clip">{{ title(row) }}</span>
        </button>
        <button
          v-if="row.item.layer?.group"
          type="button"
          class="icon-btn"
          :title="'Ungroup ' + row.item.layer.group"
          :aria-label="'Ungroup ' + row.item.layer.group"
          @click="$emit('layout', [row], 'ungroup')"
        >
          <AppIcon name="group" :size="15" />
        </button>
        <button
          type="button"
          class="icon-btn"
          :aria-label="(row.item.layer?.locked ? 'Unlock ' : 'Lock ') + title(row)"
          :title="row.item.layer?.locked ? 'Unlock layer' : 'Lock layer'"
          @click="$emit('edit', row, 'locked')"
        >
          <AppIcon :name="row.item.layer?.locked ? 'lock' : 'unlock'" :size="15" />
        </button>
      </div>
      <div class="layer muted original">
        <AppIcon name="image" :size="15" /><span class="clip grow">{{ name }}</span
        ><AppIcon name="lock" :size="14" />
      </div>
    </div>
  </section>
</template>
<style scoped>
.layers {
  border-top: 1px solid var(--line);
  padding: 5px 12px;
  font-size: 13px;
}
.scroll {
  max-height: clamp(64px, 13vh, 156px);
}
.icon-btn {
  width: 28px;
  height: 28px;
}
.row {
  gap: 2px;
}
.heading,
.layer,
.pick {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 31px;
  border-radius: 6px;
}
.heading {
  font-weight: 600;
}
.layer.selected {
  color: var(--action);
  background: var(--tint);
}
.original {
  padding: 0 7px;
}
.pick {
  text-align: left;
}
.pick:hover,
.heading:hover {
  color: var(--action);
  text-decoration: underline;
}
</style>
