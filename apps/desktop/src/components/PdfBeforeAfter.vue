<script setup lang="ts">
/** Before and after view for Compress PDF on the same page and zoom, starting at the page with the largest change. */
import { computed, nextTick, onUnmounted, ref, shallowRef, useTemplateRef, watch, watchEffect } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { Session } from '@/bindings/Session';
import { call } from '@/lib/bridge';
import { bytes, change } from '@/lib/format';
import type { IconName } from '@/lib/icons';
import { forget } from '@/lib/tiles';
import AppIcon from './AppIcon.vue';
import SegmentedControl from './SegmentedControl.vue';
import TileSurface from './TileSurface.vue';
import ZoomStage from './ZoomStage.vue';

const props = defineProps<{
  before: OpenedFile;
  after: OutputFile;
  /** 0-indexed page with the largest expected change. */
  initialPage?: number;
}>();

type Mode = 'split' | 'beside';
const modes: { value: Mode; label: string; icon: IconName }[] = [
  { value: 'split', label: 'Divider', icon: 'contrast' },
  { value: 'beside', label: 'Side by side', icon: 'compare' },
];

const mode = ref<Mode>('split'),
  zoom = ref(1),
  split = ref(0.5),
  page = ref(Math.max(0, props.initialPage ?? 0)),
  loading = ref(true),
  fault = ref(''),
  beforeSession = shallowRef<Session | null>(null),
  afterSession = shallowRef<Session | null>(null),
  afterHandle = ref(''),
  stage = useTemplateRef<InstanceType<typeof ZoomStage>>('stage'),
  second = useTemplateRef<InstanceType<typeof ZoomStage>>('second'),
  sheet = useTemplateRef<HTMLElement>('sheet'),
  tick = ref(0);

const pageCount = computed(() => {
  const b = beforeSession.value?.info.type === 'pdf' ? beforeSession.value.info.pages.length : 0;
  const a = afterSession.value?.info.type === 'pdf' ? afterSession.value.info.pages.length : 0;
  return Math.max(1, Math.min(b || a || 1, a || b || 1));
});

const beforeSize = computed(() => {
  const p = beforeSession.value?.info.type === 'pdf' ? beforeSession.value.info.pages[page.value] : undefined;
  return p ? { width: Math.round(p.width * (96 / 72)), height: Math.round(p.height * (96 / 72)) } : { width: 794, height: 1123 };
});

const afterSize = computed(() => {
  const p = afterSession.value?.info.type === 'pdf' ? afterSession.value.info.pages[page.value] : undefined;
  return p ? { width: Math.round(p.width * (96 / 72)), height: Math.round(p.height * (96 / 72)) } : beforeSize.value;
});

let round = 0;
function closePreview(s: Session) {
  forget(s.session);
  void call('close', { session: s.session }).catch(() => undefined);
}
function releaseSessions() {
  const b = beforeSession.value;
  const a = afterSession.value;
  const h = afterHandle.value;
  beforeSession.value = null;
  afterSession.value = null;
  afterHandle.value = '';
  if (b) closePreview(b);
  if (a) closePreview(a);
  if (h) void call('forget', { handles: [h] }).catch(() => undefined);
}

async function openPair() {
  const mine = ++round;
  loading.value = true;
  fault.value = '';
  releaseSessions();
  try {
    const outFile = await call('useOutput', { handle: props.after.handle, keep: false });
    if (mine !== round) {
      void call('forget', { handles: [outFile.handle] }).catch(() => undefined);
      return;
    }
    const [b, a] = await Promise.allSettled([
      call('open', { handle: props.before.handle }),
      call('open', { handle: outFile.handle }),
    ]);
    if (mine !== round || b.status === 'rejected' || a.status === 'rejected') {
      if (b.status === 'fulfilled') closePreview(b.value);
      if (a.status === 'fulfilled') closePreview(a.value);
      void call('forget', { handles: [outFile.handle] }).catch(() => undefined);
      if (mine === round) fault.value = 'Could not open the before and after preview for this PDF.';
      return;
    }
    afterHandle.value = outFile.handle;
    beforeSession.value = b.value;
    afterSession.value = a.value;
    const count = pageCount.value;
    page.value = Math.min(Math.max(0, props.initialPage ?? 0), count - 1);
  } catch {
    if (mine === round) fault.value = 'Could not open the before and after preview for this PDF.';
  } finally {
    if (mine === round) loading.value = false;
  }
}

watch(
  () => [props.before.handle, props.after.handle],
  () => {
    void openPair();
  },
  { immediate: true },
);

onUnmounted(() => {
  round++;
  releaseSessions();
});

const put = new WeakMap<HTMLElement, [number, number]>();
function follow(from: typeof stage.value, to: typeof stage.value) {
  tick.value++;
  if (!from?.root || !to?.root) return;
  if (to.root.scrollLeft !== from.root.scrollLeft) to.root.scrollLeft = from.root.scrollLeft;
  if (to.root.scrollTop !== from.root.scrollTop) to.root.scrollTop = from.root.scrollTop;
  put.set(to.root, [to.root.scrollLeft, to.root.scrollTop]);
}
function moved(from: typeof stage.value, to: typeof stage.value) {
  const el = from?.root,
    at = el && put.get(el);
  if (at && at[0] === el.scrollLeft && at[1] === el.scrollTop) {
    tick.value++;
    return;
  }
  if (el) put.delete(el);
  follow(from, to);
}
watch(mode, () => void nextTick(() => follow(stage.value, second.value)));

function setZoom(z: number) {
  zoom.value = z;
  stage.value?.zoomTo(z);
}

const cut = ref(0);
watchEffect(
  () => {
    void tick.value;
    void zoom.value;
    void mode.value;
    void page.value;
    const r = stage.value?.root?.getBoundingClientRect(),
      s = sheet.value?.getBoundingClientRect();
    cut.value = r && s ? r.left + r.width * split.value - s.left : 0;
  },
  { flush: 'post' },
);

function drag(e: PointerEvent) {
  const el = e.currentTarget as HTMLElement,
    r = el.parentElement!.getBoundingClientRect();
  el.setPointerCapture(e.pointerId);
  const move = (m: PointerEvent) => {
    split.value = Math.min(0.98, Math.max(0.02, (m.clientX - r.left) / r.width));
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
}

function nudge(by: number) {
  split.value = Math.min(0.98, Math.max(0.02, split.value + by));
}

function stepPage(delta: number) {
  page.value = Math.min(pageCount.value - 1, Math.max(0, page.value + delta));
}
</script>
<template>
  <section class="pdf-compare" aria-label="Before and after PDF preview">
    <div class="bar" role="toolbar" aria-label="Before and after controls">
      <SegmentedControl v-model="mode" label="Comparison view" named :options="modes" />
      <div v-if="pageCount > 1" class="row pager" role="group" aria-label="Page">
        <button type="button" class="btn" :disabled="page <= 0" aria-label="Previous page" @click="stepPage(-1)">
          <AppIcon name="back" :size="15" />
        </button>
        <span class="num muted">Page {{ page + 1 }} of {{ pageCount }}</span>
        <button type="button" class="btn" :disabled="page >= pageCount - 1" aria-label="Next page" @click="stepPage(1)">
          <AppIcon name="front" :size="15" />
        </button>
      </div>
      <span class="grow" />
      <div class="row sizes" role="group" aria-label="Magnification">
        <button
          v-for="z in [1, 2, 4]"
          :key="z"
          type="button"
          class="btn num"
          :aria-pressed="Math.abs(zoom - z) < 0.001"
          @click="setZoom(z)"
        >
          {{ z * 100 }}%
        </button>
      </div>
    </div>
    <p v-if="fault" class="note warn" role="alert">{{ fault }}</p>
    <p v-else-if="loading || !beforeSession || !afterSession" class="muted pad" role="status">
      Preparing before and after preview…
    </p>
    <div v-else class="views" :class="{ two: mode === 'beside' }">
      <ZoomStage
        ref="stage"
        v-model:zoom="zoom"
        :width="beforeSize.width"
        :height="beforeSize.height"
        pan
        @scrolled="moved(stage, second)"
      >
        <template #default="{ root }">
          <div ref="sheet" class="sheet">
            <TileSurface
              class="paper"
              :session="beforeSession.session"
              :version="beforeSession.version"
              :page="page"
              :width="beforeSize.width"
              :height="beforeSize.height"
              :zoom="zoom"
              :root="root"
              label="Original page"
            />
            <div v-if="mode === 'split'" class="after" :style="{ clipPath: `inset(0 0 0 ${Math.max(0, cut)}px)` }">
              <TileSurface
                class="paper"
                :session="afterSession.session"
                :version="afterSession.version"
                :page="page"
                :width="afterSize.width"
                :height="afterSize.height"
                :zoom="(zoom * beforeSize.width) / afterSize.width"
                :root="root"
                label="Compressed page"
              />
            </div>
          </div>
        </template>
        <template #over>
          <div class="tag left">
            <strong>Original</strong><span class="num">{{ bytes(before.bytes) }}</span>
          </div>
          <template v-if="mode === 'split'">
            <div class="tag right">
              <strong>Compressed</strong><span class="num">{{ bytes(after.facts.bytes) }}</span>
            </div>
            <div
              class="divider"
              :style="{ left: `${split * 100}%` }"
              role="slider"
              tabindex="0"
              aria-label="Comparison divider"
              :aria-valuenow="Math.round(split * 100)"
              aria-valuemin="2"
              aria-valuemax="98"
              @pointerdown="drag"
              @keydown.left.prevent="nudge(-0.02)"
              @keydown.right.prevent="nudge(0.02)"
            >
              <i />
            </div>
          </template>
        </template>
      </ZoomStage>
      <ZoomStage
        v-if="mode === 'beside'"
        ref="second"
        led
        v-model:zoom="zoom"
        :width="beforeSize.width"
        :height="beforeSize.height"
        pan
        @scrolled="moved(second, stage)"
      >
        <template #default="{ root }">
          <TileSurface
            class="paper"
            :session="afterSession.session"
            :version="afterSession.version"
            :page="page"
            :width="afterSize.width"
            :height="afterSize.height"
            :zoom="(zoom * beforeSize.width) / afterSize.width"
            :root="root"
            label="Compressed page"
          />
        </template>
        <template #over>
          <div class="tag left">
            <strong>Compressed</strong><span class="num">{{ bytes(after.facts.bytes) }}</span>
          </div>
        </template>
      </ZoomStage>
    </div>
    <p class="summary num">
      <span
        >{{ bytes(before.bytes) }} → {{ bytes(after.facts.bytes) }} ({{
          change(before.bytes, after.facts.bytes).toLowerCase()
        }})</span
      >
      <span v-if="initialPage !== undefined && page === initialPage && pageCount > 1" class="muted">
        · Page with the largest change
      </span>
    </p>
  </section>
</template>
<style scoped>
.pdf-compare {
  display: grid;
  grid-template-rows: auto minmax(340px, 1fr) auto;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  overflow: hidden;
  background: var(--panel);
  min-width: 0;
}
.bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--line);
}
.pager {
  gap: 6px;
}
.pager .btn,
.sizes .btn {
  min-height: 30px;
  padding: 0 9px;
}
.sizes {
  gap: 4px;
}
.sizes .btn[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
}
.pad {
  padding: 20px;
}
.views {
  display: grid;
  min-height: 340px;
  height: 46vh;
  max-height: 540px;
  min-width: 0;
}
.two {
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 2px;
  background: var(--line-strong);
}
.sheet,
.after {
  position: absolute;
  inset: 0;
}
.paper {
  background: #fff;
}
.tag {
  position: absolute;
  top: 12px;
  display: flex;
  gap: 7px;
  padding: 5px 10px;
  border-radius: 9px;
  background: var(--raised);
  box-shadow: var(--shadow-2);
  font-size: 12.5px;
  z-index: 4;
  pointer-events: none;
}
.tag span {
  color: var(--muted);
}
.left {
  left: 12px;
}
.right {
  right: 12px;
}
.divider {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 32px;
  margin-left: -16px;
  cursor: ew-resize;
  z-index: 3;
  touch-action: none;
  outline: none;
}
.divider::before {
  content: '';
  position: absolute;
  left: 15px;
  top: 0;
  bottom: 0;
  width: 2px;
  background: #fff;
  box-shadow: 0 0 0 1px rgb(0 0 0 / 0.25);
}
.divider i {
  position: absolute;
  left: 0;
  top: 50%;
  width: 32px;
  height: 32px;
  translate: 0 -50%;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 2px 8px rgb(0 0 0 / 0.35);
}
.divider i::before {
  content: '';
  position: absolute;
  inset: 11px 8px;
  background: linear-gradient(90deg, #116449 2px, transparent 2px 7px, #116449 7px 9px, transparent 9px 14px, #116449 14px);
  width: 16px;
}
.divider:focus-visible i {
  outline: 3px solid var(--focus);
  outline-offset: 2px;
}
.summary {
  margin: 0;
  padding: 7px 12px;
  border-top: 1px solid var(--line);
  font-size: 12.5px;
  color: var(--muted);
}
</style>
