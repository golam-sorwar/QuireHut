<script setup lang="ts">
/** One page or picture drawn from tiles that cover only what is visible. */
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import { TILE, tile, pruneTiles } from '@/lib/tiles';
const props = defineProps<{
  session: string;
  version: number;
  /** A paragraph being typed: a number for its state, and the part of the page that may differ. */
  draft?: { n: number; area: Area } | null;
  /** Shows the page as it was when the document was opened. */
  before?: boolean;
  page: number;
  width: number;
  height: number;
  zoom: number;
  root?: HTMLElement | null;
  label: string;
  reader?: boolean;
  thumbnail?: boolean;
}>();
const emit = defineEmits<{ painted: [number] }>();
const box = useTemplateRef<HTMLElement>('box'),
  layer = useTemplateRef<HTMLElement>('layer'),
  preview = useTemplateRef<HTMLElement>('preview');
const failed = ref(false),
  near = shallowRef(false);
const ratio = Math.min(2, window.devicePixelRatio || 1);
const scale = computed(() => props.zoom * ratio);
let round = 0,
  alive = true,
  watcher: IntersectionObserver | null = null,
  timer = 0,
  frame = 0,
  lastWindow = '';
let wanted = new Map<string, number>();
let previousTop = 0,
  down = true,
  previewId = '';

function clearPreview() {
  previewId = '';
  preview.value?.replaceChildren();
}

// Share the sidebar's low-resolution draw. It never signals a finished paint.
function showPreview(stamp: string, scale: number) {
  if (previewId === stamp) return;
  clearPreview();
  previewId = stamp;
  const { session, version, page, width, height } = props;
  const w = Math.max(1, Math.round(width * scale)),
    h = Math.max(1, Math.round(height * scale));
  void tile(
    { session, version, page, scale, x: 0, y: 0, w, h },
    () => alive && previewId === stamp,
    () => ([...wanted.values()].some((p) => p > 0) ? 20 : -1),
  )
    .then((c) => {
      if (c && alive && previewId === stamp) preview.value?.replaceChildren(copy(c));
    })
    .catch(() => {
      // Detail tiles can still succeed without a preview.
      if (previewId === stamp) clearPreview();
    });
}

const pending = new Map<string, Promise<void>>();

async function refresh(scrolling = false) {
  const el = box.value,
    host = layer.value;
  if (!el || !host || !near.value) return;
  const s = scale.value,
    W = Math.max(1, Math.round(props.width * s)),
    H = Math.max(1, Math.round(props.height * s));
  const r = el.getBoundingClientRect(),
    v = props.root?.getBoundingClientRect() ?? new DOMRect(0, 0, innerWidth, innerHeight);
  const top = props.root?.scrollTop ?? 0;
  if (top !== previousTop) down = top > previousTop;
  previousTop = top;
  const pad = 160,
    above = props.reader ? (down ? 48 : 480) : pad,
    below = props.reader ? (down ? 480 : 48) : pad,
    k = W / Math.max(1, r.width);
  const x0 = Math.max(0, Math.floor(((v.left - r.left - pad) * k) / TILE)),
    x1 = Math.min(Math.ceil(W / TILE), Math.ceil(((v.right - r.left + pad) * k) / TILE));
  const y0 = Math.max(0, Math.floor(((v.top - r.top - above) * k) / TILE)),
    y1 = Math.min(Math.ceil(H / TILE), Math.ceil(((v.bottom - r.top + below) * k) / TILE));
  const draft = props.draft?.n ?? 0,
    stamp = `${props.session}/${props.version}/${props.page}/${s.toFixed(4)}/${+!!props.before}/${W}/${H}`,
    a = props.draft?.area,
    // Tiles that the typing does not reach stay as they are.
    settled = (x: number, y: number, w: number, h: number) =>
      !a || a.x * s >= x + w + 2 || (a.x + a.w) * s <= x - 2 || a.y * s >= y + h + 2 || (a.y + a.h) * s <= y - 2;
  const left = Math.floor(((v.left - r.left) * k) / TILE),
    right = Math.ceil(((v.right - r.left) * k) / TILE),
    first = Math.floor(((v.top - r.top) * k) / TILE),
    last = Math.ceil(((v.bottom - r.top) * k) / TILE);
  const windowKey = [stamp, draft, x0, x1, y0, y1, left, right, first, last, down].join();
  if (scrolling && lastWindow === windowKey) return;
  lastWindow = windowKey;
  const mine = ++round;
  const jobs: Promise<void>[] = [];
  const keep = new Map<string, number>();
  const missing: { id: string; x: number; y: number; w: number; h: number; same: boolean }[] = [];
  const drawn = new Set([...host.children].map((c) => (c as HTMLElement).dataset.id));
  for (let ty = y0; ty < y1; ty++)
    for (let tx = x0; tx < x1; tx++) {
      const x = tx * TILE,
        y = ty * TILE,
        w = Math.min(TILE, W - x),
        h = Math.min(TILE, H - y),
        same = settled(x, y, w, h),
        id = `${stamp}/${tx}/${ty}/${same ? 0 : draft}`;
      if (w <= 0 || h <= 0) continue;
      const visible = tx >= left && tx < right && ty >= first && ty < last && r.bottom > v.top && r.top < v.bottom;
      const ahead = down ? ty >= last || r.top >= v.bottom : ty < first || r.bottom <= v.top;
      keep.set(id, props.thumbnail ? -5 : visible ? 10 : ahead ? -2 : -3);
      if (!drawn.has(id)) missing.push({ id, x, y, w, h, same });
    }
  wanted = keep;
  const small = Math.min(118 / props.width, 150 / props.height) * ratio;
  if (props.reader && !props.before && !props.draft && small < s && missing.length) showPreview(stamp, small);
  else clearPreview();
  pruneTiles();
  const priority = (id: string) => wanted.get(id) ?? -Infinity;
  missing.sort((a, b) => priority(b.id) - priority(a.id));
  for (const { id, x, y, w, h, same } of missing) {
    // Two successive viewports often share most of their tiles. Keep those
    // requests alive so even a slow reply can paint during a long scroll.
    const existing = pending.get(id);
    if (existing) {
      jobs.push(existing);
      continue;
    }
    const job = tile(
      {
        session: props.session,
        version: props.version,
        draft: same ? 0 : draft,
        before: props.before,
        page: props.page,
        scale: s,
        x,
        y,
        w,
        h,
      },
      () => alive && wanted.has(id),
      () => priority(id),
    )
      .then((c) => {
        if (!c || !alive || !wanted.has(id)) return;
        // A canvas can only be in one place; views showing the same tile twice get a copy.
        const n = c.isConnected ? copy(c) : c;
        n.dataset.id = id;
        Object.assign(n.style, {
          left: `${(x / W) * 100}%`,
          top: `${(y / H) * 100}%`,
          width: `${(w / W) * 100}%`,
          height: `${(h / H) * 100}%`,
        });
        host.append(n);
      })
      .finally(() => pending.delete(id));
    pending.set(id, job);
    jobs.push(job);
  }
  try {
    await Promise.all(jobs);
    if (alive && mine === round) failed.value = false;
  } catch {
    if (alive && mine === round) failed.value = true;
    return;
  }
  // Old tiles stay underneath until their replacements have arrived.
  if (!alive || mine !== round) return;
  for (const c of [...host.children]) if (!keep.has((c as HTMLElement).dataset.id ?? '')) c.remove();
  clearPreview();
  pruneTiles();
  if (keep.size) emit('painted', draft);
}
function copy(c: HTMLCanvasElement) {
  const n = document.createElement('canvas');
  n.width = c.width;
  n.height = c.height;
  n.getContext('2d')?.drawImage(c, 0, 0);
  return n;
}
function soon(ms = 60) {
  clearTimeout(timer);
  timer = window.setTimeout(() => void refresh(), ms);
}
// Do not wait for scrolling to stop. A trackpad can send events on every frame.
function onScroll() {
  if (frame || !near.value) return;
  frame = requestAnimationFrame(() => {
    frame = 0;
    void refresh(true);
  });
}
onMounted(() => {
  watcher = new IntersectionObserver(
    (e) => {
      near.value = e.some((x) => x.isIntersecting);
      if (near.value) soon(0);
      else {
        round++;
        lastWindow = '';
        wanted.clear();
        clearPreview();
        pruneTiles();
        layer.value?.replaceChildren();
      }
    },
    { root: props.root ?? null, rootMargin: props.reader ? '500px' : '300px' },
  );
  if (box.value) watcher.observe(box.value);
});
watch([() => props.root, near], ([root, active], _, cleanup) => {
  if (!active || !root) return;
  previousTop = root.scrollTop;
  root.addEventListener('scroll', onScroll, { passive: true });
  cleanup(() => root.removeEventListener('scroll', onScroll));
});
watch(
  () => [props.session, props.version, props.page, props.draft?.n, props.before, props.reader],
  () => {
    round++;
    clearPreview();
    wanted.clear();
    pruneTiles();
    soon(0);
  },
);
watch(
  () => [props.zoom, props.width, props.height],
  () => soon(120),
);
onBeforeUnmount(() => {
  alive = false;
  cancelAnimationFrame(frame);
  wanted.clear();
  round++;
  watcher?.disconnect();
  clearPreview();
  pruneTiles();
  clearTimeout(timer);
  // The picture cache holds these canvases; one left in place would keep the whole closed page alive.
  layer.value?.replaceChildren();
});
defineExpose({ refresh: () => soon(0) });
</script>
<template>
  <div
    ref="box"
    class="surface"
    role="group"
    :aria-label="label"
    :style="{ width: `${width * zoom}px`, height: `${height * zoom}px` }"
  >
    <div v-if="reader" ref="preview" class="preview" aria-hidden="true" />
    <div ref="layer" class="layer" role="img" :aria-label="label" />
    <div v-if="failed" class="failed">
      <span>This page couldn’t be drawn.</span><button type="button" class="btn" @click="soon(0)">Try again</button>
    </div>
    <slot />
  </div>
</template>
<style scoped>
.surface {
  position: relative;
  background: #fff;
}
.preview,
.layer {
  position: absolute;
  inset: 0;
  overflow: hidden;
}
.preview :deep(canvas) {
  width: 100%;
  height: 100%;
  pointer-events: none;
}
.layer :deep(canvas) {
  position: absolute;
}
.failed {
  position: absolute;
  inset: 0;
  display: grid;
  place-content: center;
  justify-items: center;
  gap: 10px;
  background: var(--panel);
  color: var(--muted);
}
</style>
