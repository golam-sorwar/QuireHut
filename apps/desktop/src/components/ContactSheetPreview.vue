<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { draw } from '@/lib/bridge';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Values } from '@/lib/tools';
import { papers } from '@/lib/papers';
import AppIcon from './AppIcon.vue';

type Placement = { zoom: number; x: number; y: number };
const props = defineProps<{ files: OpenedFile[]; values: Values }>();
const emit = defineEmits<{ 'update:placements': [Record<string, Placement>] }>();

const SHAPES: Record<string, [number, number]> = { ...papers, '4:5': [480, 600], '9:16': [540, 960], '16:9': [960, 540] };
const PRESETS: Record<string, [number, number]> = {
  grid: [0, 0],
  '2-side': [2, 1],
  '2-stack': [1, 2],
  '3-row': [3, 1],
  '3-stack': [1, 3],
  '4-grid': [2, 2],
  '5-grid': [3, 2],
  '6-grid': [3, 2],
  '7-grid': [4, 2],
  '8-grid': [4, 2],
  '9-grid': [3, 3],
};

const shape = computed<[number, number]>(() => {
  const name = String(props.values.paper ?? 'a4');
  const [aw, ah] = SHAPES[name] ?? papers.a4 ?? [595.28, 841.89];
  const land = props.values.landscape === 'landscape';
  return land && aw !== ah ? [ah, aw] : [aw, ah];
});
const grid = computed<[number, number]>(() => {
  const key = String(props.values.arrangement ?? 'grid');
  if (key === 'grid') return [Math.max(1, Number(props.values.columns ?? 3)), Math.max(1, Number(props.values.rows ?? 4))];
  return PRESETS[key] ?? [3, 4];
});
const gap = computed(() => Math.max(0, Number(props.values.gap ?? 12)));
const radius = computed(() => Math.max(0, Number(props.values.radius ?? 0)));
const bg = computed(() => String(props.values.background ?? '#ffffff'));

type PlaceMap = Record<string, Placement>;
function readPlacements(): PlaceMap {
  try {
    const raw = JSON.parse(String(props.values.placements || '{}'));
    if (Array.isArray(raw)) {
      const out: PlaceMap = {};
      raw.forEach((p, i) => {
        const h = props.files[i]?.handle;
        if (h) out[h] = { zoom: Number(p?.zoom) || 1, x: Number(p?.x) || 0, y: Number(p?.y) || 0 };
      });
      return out;
    }
    if (raw && typeof raw === 'object') {
      const out: PlaceMap = {};
      for (const [k, p] of Object.entries(raw as Record<string, any>))
        out[k] = { zoom: Number((p as any)?.zoom) || 1, x: Number((p as any)?.x) || 0, y: Number((p as any)?.y) || 0 };
      return out;
    }
  } catch {}
  return {};
}
const places = ref<PlaceMap>(readPlacements());
watch(
  () => props.values.placements,
  () => {
    places.value = readPlacements();
  },
);

function place(i: number): Placement {
  const h = props.files[i]?.handle;
  return (h ? places.value[h] : undefined) ?? { zoom: 1, x: 0, y: 0 };
}
function setPlace(i: number, next: Placement) {
  const h = props.files[i]?.handle;
  if (!h) return;
  const map = {
    ...readPlacements(),
    ...places.value,
    [h]: {
      zoom: Math.min(8, Math.max(0.5, next.zoom)),
      x: Math.min(1, Math.max(-1, next.x)),
      y: Math.min(1, Math.max(-1, next.y)),
    },
  };
  places.value = map;
  emit('update:placements', map);
}

const selected = ref(0);
watch(
  () => props.files.length,
  (n) => {
    if (selected.value >= n) selected.value = Math.max(0, n - 1);
  },
);

const thumbs = ref<Record<string, string>>({});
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
    thumbs.value = { ...thumbs.value, [handle]: c.toDataURL('image/jpeg', 0.82) };
  } catch {
    /* keep empty */
  } finally {
    loading.delete(handle);
  }
}
watch(
  () => props.files.map((f) => f.handle).join('|'),
  () => {
    for (const f of props.files) void load(f.handle);
  },
  { immediate: true },
);

const box = computed(() => {
  const [w, h] = shape.value;
  const maxW = 520;
  const scale = maxW / w;
  return { w, h, scale, W: w * scale, H: h * scale };
});
const cells = computed(() => {
  const [c, r] = grid.value;
  const [w, h] = shape.value;
  const g = gap.value;
  const cw = Math.max(10, (w - g * (c + 1)) / c);
  const ch = Math.max(10, (h - g * (r + 1)) / r);
  const out: { i: number; x: number; y: number; w: number; h: number }[] = [];
  for (let i = 0; i < c * r; i++) {
    const col = i % c;
    const row = Math.floor(i / c);
    out.push({ i, x: g + col * (cw + g), y: g + row * (ch + g), w: cw, h: ch });
  }
  return out;
});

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
  const s = box.value.scale;
  const cell = cells.value[d.i];
  if (!cell) return;
  const dx = (e.clientX - d.x) / s;
  const dy = (e.clientY - d.y) / s;
  // move image: dragging right should reveal left side => decrease x? natural: drag moves image
  const slack = Math.max(cell.w, cell.h) / 2;
  const nx = d.px + dx / Math.max(1, slack / 2);
  const ny = d.py - dy / Math.max(1, slack / 2);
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
function reset(i: number) {
  setPlace(i, { zoom: 1, x: 0, y: 0 });
}

onBeforeUnmount(() => {
  dragging.value = null;
});

function styleFor(i: number) {
  const p = place(i);
  // Pan in percent of the element. When zoom==1 and x==0 y==0 => centered.
  const tx = p.x * 25;
  const ty = -p.y * 25;
  return {
    transform: `translate(${tx}%, ${ty}%) scale(${p.zoom})`,
    transformOrigin: 'center center',
  };
}
</script>

<template>
  <section v-if="files.length" class="sheet-preview" aria-label="Contact sheet preview">
    <div class="head">
      <p class="muted">Drag a photo to move it. Use the mouse wheel to zoom.</p>
      <button v-if="files[selected]" type="button" class="btn quiet small" @click="reset(selected)">Reset photo</button>
    </div>
    <div
      class="sheet"
      :style="{ width: box.W + 'px', height: box.H + 'px', background: bg }"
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
          left: cell.x * box.scale + 'px',
          top: cell.y * box.scale + 'px',
          width: cell.w * box.scale + 'px',
          height: cell.h * box.scale + 'px',
          borderRadius: Math.min(radius, cell.w / 2, cell.h / 2) * box.scale + 'px',
        }"
        @pointerdown="down($event, cell.i)"
        @wheel.prevent="wheel($event, cell.i)"
      >
        <template v-if="files[cell.i]">
          <img
            v-if="thumbs[files[cell.i]!.handle]"
            :src="thumbs[files[cell.i]!.handle]!"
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
  background: color-mix(in srgb, var(--sunken) 70%, transparent);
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
  object-fit: cover;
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
