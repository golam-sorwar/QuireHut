<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { SystemCareSnapshot } from '@/lib/system-care/contract';
import { storageMap } from '@/lib/system-care/storage/analytics';
import { tileLabel, type Colour } from '@/lib/system-care/storage/model';
import { bytes, exact, plural } from '@/lib/format';
import CareIcon from '../CareIcon.vue';
import { blockIcon } from '@/lib/system-care/storage/drive';
import AppIcon from '@/components/AppIcon.vue';

type Entry = NonNullable<SystemCareSnapshot['folder']>['rows'][number];
const props = defineProps<{
  rows: Entry[];
  total: number;
  now?: number;
  colour?: Colour;
  changes?: Map<string, number> | null;
  canEnter?: boolean;
}>();
const emit = defineEmits<{ show: [entry: Entry]; enter: [token: string] }>();
const tiles = computed(() =>
  storageMap(props.rows, props.total).map((tile) => {
    const parts = tile.row?.parts;
    const inner =
      parts?.length && tile.row && tile.height > 24 && tile.width > 12
        ? storageMap(
            parts.map((logical) => ({ ...tile.row!, logical })),
            tile.size,
          )
        : [];
    return { ...tile, inner };
  }),
);
function tag(row: Entry) {
  return tileLabel(row, props.colour ?? 'type', props.now ?? Date.now(), props.changes ?? null);
}
const index = ref(0);
watch(tiles, () => (index.value = 0));
const selected = computed(() => tiles.value[index.value]);
const percentage = (size: number) =>
  (size / props.total).toLocaleString(undefined, { style: 'percent', maximumFractionDigits: 1 });
</script>

<template>
  <div v-if="selected && tiles.some((tile) => tile.row)" class="explorer" data-testid="sc-file-map">
    <div class="map" role="group" aria-label="Explore the largest entries by file size">
      <button
        v-for="(tile, position) in tiles"
        :key="position"
        type="button"
        class="tile"
        :class="tile.row ? tag(tile.row).tone : 'remainder'"
        :style="{ left: tile.x + '%', top: tile.y + '%', width: tile.width + '%', height: tile.height + '%' }"
        :title="(tile.row?.name ?? 'Other measured items') + ' · ' + exact(tile.size)"
        :aria-label="'Inspect ' + (tile.row?.name ?? 'other measured items') + ', ' + percentage(tile.size)"
        :aria-pressed="index === position"
        @click="index = position"
      >
        <span v-if="tile.inner.length" class="inner" aria-hidden="true">
          <i
            v-for="(part, k) in tile.inner"
            :key="k"
            :style="{ left: part.x + '%', top: part.y + '%', width: part.width + '%', height: part.height + '%' }"
          ></i>
        </span>
        <span v-if="tile.width > 12 && tile.height > 15" class="tile-label">
          <CareIcon v-if="tile.height > 28" :name="tile.row?.project ? 'code' : blockIcon(tile.row?.name ?? 'Other')" />
          <bdi>{{ tile.row ? position + 1 + ' · ' + tile.row.name : 'Other' }}</bdi>
          <small v-if="tile.height > 28">{{ bytes(tile.size) }}</small>
          <small v-if="tile.row && tile.width > 24 && tile.height > 54">{{ tag(tile.row).text }}</small>
        </span>
      </button>
    </div>
    <div class="readout">
      <div role="status">
        <span class="num share">{{ percentage(selected.size) }}</span>
        <span class="hint"> of measured bytes</span>
        <bdi :title="selected.row?.name">{{
          selected.row ? (selected.row.directory ? 'Folder · ' : 'File · ') + selected.row.name : 'Other measured items'
        }}</bdi>
        <span v-if="selected.row" class="hint">{{ tag(selected.row).text }} · </span>
        <span class="hint num"
          >{{ bytes(selected.size) }}<template v-if="selected.row"> · {{ plural(selected.row.files, 'file') }}</template></span
        >
      </div>
      <button
        v-if="canEnter && selected.row?.token"
        class="btn primary"
        type="button"
        data-testid="sc-drill"
        @click="emit('enter', selected.row.token)"
      >
        <AppIcon name="open" :size="16" />Open folder
      </button>
      <button v-if="selected.row" class="btn" type="button" @click="emit('show', selected.row)">
        <AppIcon name="table" :size="16" />Show in list
      </button>
      <p v-else class="hint">Smaller items and measured bytes outside the list.</p>
    </div>
  </div>
</template>

<style scoped>
.tile-label :deep(img) {
  width: clamp(34px, 6cqw, 76px);
  max-width: 100%;
  max-height: 46%;
  object-fit: contain;
}
.explorer {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(150px, 27%);
  gap: 16px;
  align-items: center;
}
.map {
  position: relative;
  height: clamp(168px, 21cqw, 228px);
  isolation: isolate;
}
.tile {
  position: absolute;
  border: 2px solid var(--panel);
  overflow: hidden;
  border-radius: var(--r);
  background: var(--qh-forest);
  color: white;
  display: grid;
  place-items: center;
  text-align: left;
  padding: 0;
  min-width: 0;
}
.inner,
.inner i {
  position: absolute;
  inset: 0;
  pointer-events: none;
}
.inner i {
  border: 1px solid currentColor;
  opacity: 0.19;
}
.inner i:nth-child(even) {
  background: currentColor;
  opacity: 0.08;
}
.tile.teal {
  background: #0b5a63;
}
.tile.forest {
  background: #083a28;
}
.tile.mint {
  background: var(--qh-mint);
  color: var(--qh-slate);
}
.tile.ink {
  background: var(--qh-slate);
}
.tile.amber {
  background: var(--qh-amber);
  color: var(--qh-slate);
}
.tile.unknown,
.tile.remainder {
  background: var(--sunken);
  color: var(--ink);
}
.tile:hover,
.tile:focus-visible,
.tile[aria-pressed='true'] {
  box-shadow: inset 0 0 0 2px currentColor;
  outline: 2px solid var(--action);
  outline-offset: -1px;
  z-index: 1;
}
.tile:focus-visible {
  outline: 3px solid var(--ink);
  outline-offset: 1px;
}
.tile-label {
  position: relative;
  display: grid;
  justify-items: start;
  gap: 3px;
  max-width: 100%;
  padding: 5px 9px;
  min-width: 0;
  font: 500 13px var(--display);
}
.tile-label bdi,
.readout bdi {
  display: block;
  max-width: 100%;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tile-label small {
  white-space: nowrap;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: 12px;
}
.readout {
  display: grid;
  gap: 10px;
  justify-items: start;
}
.readout > div {
  max-width: 100%;
  min-width: 0;
}
.readout bdi {
  margin: 6px 0 3px;
}
.share {
  display: block;
  font: 500 26px var(--display);
  color: var(--action);
}
@media (forced-colors: active) {
  .map .tile {
    border: 2px solid ButtonText;
  }
  .tile[aria-pressed='true'] {
    outline: 3px solid Highlight;
  }
}
@container (max-width:540px) {
  .explorer {
    grid-template-columns: 1fr;
  }
  .readout {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
}
</style>
