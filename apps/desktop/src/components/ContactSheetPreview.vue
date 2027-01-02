<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { draw } from '@/lib/bridge';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Values } from '@/lib/tools';
import { photoPlaces, position, sheetLayout, type Placement } from '@/lib/contactSheet';
import AppIcon from './AppIcon.vue';

const props = defineProps<{ files: OpenedFile[]; values: Values }>();
const emit = defineEmits<{ 'update:placements': [Record<string, Placement>] }>();

const layout = computed(() => sheetLayout(props.values));
const sheet = ref<HTMLElement>();
const page = ref(0);
const pages = computed(() => (layout.value.count ? Math.ceil(props.files.length / layout.value.count) : 0));
const first = computed(() => page.value * layout.value.count);
watch(pages, (n) => (page.value = Math.max(0, Math.min(n - 1, page.value))));
const radius = computed(() => Math.max(0, Number(props.values.radius ?? 0)));
const bg = computed(() => String(props.values.background ?? '#ffffff'));

const places = computed(() => photoPlaces(props.values, props.files));
function place(i: number): Placement {
  const h = props.files[i]?.handle;
  return (h ? places.value[h] : undefined) ?? position(null);
}
function setPlace(i: number, next: Placement) {
  const h = props.files[i]?.handle;
  if (h) emit('update:placements', { ...places.value, [h]: position(next) });
}

const selected = ref(0);
watch([first, () => layout.value.count], ([i]) => (selected.value = i));
watch(
  () => props.files.length,
  (n) => {
    if (selected.value >= n) selected.value = Math.max(0, n - 1);
  },
);

const thumbs = ref<Record<string, { url: string; aspect: number }>>({});
const loading = new Set<string>();
async function load(handle: string) {
  if (thumbs.value[handle] || loading.has(handle)) return;
  loading.add(handle);
  try {
    const p = await draw('thumb', { handle, max: 480 });
    const c = document.createElement('canvas');
    c.width = p.width;
    c.height = p.height;
    c.getContext('2d')?.putImageData(new ImageData(p.data, p.width, p.height), 0, 0);
    thumbs.value = { ...thumbs.value, [handle]: { url: c.toDataURL('image/png'), aspect: p.width / p.height } };
  } catch {
    /* keep empty */
  } finally {
    loading.delete(handle);
  }
}
const cells = computed(() => {
  const { count, cell } = layout.value;
  return Array.from({ length: Math.min(count, Math.max(0, props.files.length - first.value)) }, (_, i) => ({
    i: i + first.value,
    ...cell(i),
  }));
});
watch(
  () => cells.value.map(({ i }) => props.files[i]!.handle),
  (handles) => {
    for (const id of handles) void load(id);
  },
  { immediate: true },
);

function slack(i: number) {
  const { w, h } = layout.value.cell(0);
  const ratio = thumbs.value[props.files[i]!.handle]?.aspect ?? w / h;
  const scale = place(i).zoom;
  const x = Math.abs(1 - Math.min(1, (h * ratio) / w) * scale) / 2;
  const y = Math.abs(1 - Math.min(1, w / ratio / h) * scale) / 2;
  return { x, y };
}

const dragging = ref<{ i: number; x: number; y: number; px: number; py: number } | null>(null);
function down(e: PointerEvent, i: number) {
  if (i >= props.files.length) return;
  selected.value = i;
  const p = place(i);
  dragging.value = { i, x: e.clientX, y: e.clientY, px: p.x, py: p.y };
  (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
}
function move(e: PointerEvent) {
  const d = dragging.value;
  if (!d) return;
  if (!sheet.value || !props.files[d.i]) return;
  const cell = layout.value.cell(0);
  const s = sheet.value.clientWidth / layout.value.width;
  const { x, y } = slack(d.i);
  const nx = x ? d.px + (e.clientX - d.x) / (s * cell.w * x) : d.px;
  const ny = y ? d.py - (e.clientY - d.y) / (s * cell.h * y) : d.py;
  setPlace(d.i, { ...place(d.i), x: nx, y: ny });
}
function up() {
  dragging.value = null;
}
function wheel(e: WheelEvent, i: number) {
  if (i >= props.files.length) return;
  e.preventDefault();
  selected.value = i;
  const p = place(i);
  const factor = e.deltaY < 0 ? 1.08 : 0.92;
  setPlace(i, { ...p, zoom: p.zoom * factor });
}
function adjust(e: KeyboardEvent, i: number) {
  const next = place(i);
  const p = { ...next };
  if (e.key === 'ArrowRight') p.x += 0.1;
  else if (e.key === 'ArrowLeft') p.x -= 0.1;
  else if (e.key === 'ArrowUp') p.y += 0.1;
  else if (e.key === 'ArrowDown') p.y -= 0.1;
  else if (e.key === '+' || e.key === '=') p.zoom *= 1.08;
  else if (e.key === '-') p.zoom *= 0.92;
  else return;
  e.preventDefault();
  setPlace(i, p);
}
function reset(i: number) {
  setPlace(i, { zoom: 1, x: 0, y: 0 });
}

onBeforeUnmount(() => {
  dragging.value = null;
});

function styleFor(i: number) {
  const p = place(i);
  const { x, y } = slack(i);
  const tx = p.x * x * 100;
  const ty = -p.y * y * 100;
  return {
    transform: `translate(${tx}%, ${ty}%) scale(${p.zoom})`,
    transformOrigin: 'center center',
  };
}
</script>

<template>
  <section v-if="files.length" class="sheet-preview" aria-label="Contact sheet preview">
    <p v-if="!layout.count" class="hint">Use at least two places and leave room for each photo.</p>
    <div v-if="pages > 1" class="row">
      <button type="button" class="btn quiet" :disabled="page === 0" @click="page--">Previous sheet</button>
      <span>{{ page + 1 }} / {{ pages }}</span>
      <button type="button" class="btn quiet" :disabled="page + 1 >= pages" @click="page++">Next sheet</button>
    </div>
    <div class="head">
      <p class="muted">Drag or use the arrow keys to move a photo. Zoom with the wheel or + and −.</p>
      <button v-if="files[selected]" type="button" class="btn quiet small" @click="reset(selected)">Reset photo</button>
    </div>
    <div
      v-if="layout.count"
      ref="sheet"
      class="sheet"
      :style="{ width: 'min(100%, 520px)', aspectRatio: layout.width + '/' + layout.height, background: bg }"
      @pointermove="move"
      @pointerup="up"
      @pointerleave="up"
    >
      <div
        v-for="cell in cells"
        :key="cell.i"
        class="cell"
        :class="{ picked: selected === cell.i, empty: cell.i >= files.length }"
        :style="{
          left: (cell.x / layout.width) * 100 + '%',
          top: (cell.y / layout.height) * 100 + '%',
          width: (cell.w / layout.width) * 100 + '%',
          height: (cell.h / layout.height) * 100 + '%',
          borderRadius:
            (Math.min(radius, cell.w / 2, cell.h / 2) / cell.w) * 100 +
            '% / ' +
            (Math.min(radius, cell.w / 2, cell.h / 2) / cell.h) * 100 +
            '%',
        }"
        tabindex="0"
        role="group"
        :aria-label="files[cell.i]!.name"
        @focus="selected = cell.i"
        @keydown="adjust($event, cell.i)"
        @pointerdown="down($event, cell.i)"
        @wheel.prevent="wheel($event, cell.i)"
      >
        <template v-if="files[cell.i]">
          <img
            v-if="thumbs[files[cell.i]!.handle]"
            :src="thumbs[files[cell.i]!.handle]!.url"
            :alt="files[cell.i]!.name"
            class="photo"
            :style="styleFor(cell.i)"
            draggable="false"
          />
          <span v-else class="ph"><AppIcon name="image" :size="20" /></span>
          <span class="badge">{{ cell.i + 1 }}</span>
        </template>
        <span v-else class="ph muted">{{ cell.i + 1 }}</span>
      </div>
    </div>
    <p v-if="files[selected]" class="muted cap">Photo {{ selected + 1 }} of {{ files.length }}: {{ files[selected]!.name }}</p>
  </section>
</template>

<style scoped>
.sheet-preview {
  margin: 10px 0 6px;
}
.head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 8px;
}
.head p {
  margin: 0;
  font-size: 13px;
}
.small {
  padding: 4px 10px;
  font-size: 12px;
}
.sheet {
  position: relative;
  border: 1px solid var(--line);
  border-radius: 6px;
  overflow: hidden;
  box-shadow: var(--shadow-s);
  margin: 0 auto;
  max-width: 100%;
  touch-action: none;
  user-select: none;
}
.cell {
  position: absolute;
  overflow: hidden;
  background: transparent;
  border: 1px solid color-mix(in srgb, var(--line) 70%, transparent);
  cursor: grab;
  display: grid;
  place-items: center;
}
.cell:active {
  cursor: grabbing;
}
.cell.picked {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
  z-index: 2;
}
.cell.empty {
  cursor: default;
}
.photo {
  width: 100%;
  height: 100%;
  object-fit: contain;
  display: block;
  pointer-events: none;
}
.ph {
  color: var(--faint);
  font-size: 12px;
}
.badge {
  position: absolute;
  top: 4px;
  left: 4px;
  min-width: 18px;
  height: 18px;
  padding: 0 4px;
  border-radius: 9px;
  background: rgba(0, 0, 0, 0.45);
  color: #fff;
  font-size: 10px;
  line-height: 18px;
  text-align: center;
  pointer-events: none;
}
.cap {
  margin: 8px 0 0;
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
