<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import type { MenuEntry } from '@/components/work/action';
import { mediaUrl } from '@/lib/clip';
import { duration, type TakeEntry } from '@/lib/capture';
import { bytes } from '@/lib/format';
import { dateWords, detailsOf, kindWords } from './meta';
import type { CaptureTakes, SessionTake } from '../takes';

const open = defineModel<boolean>('open', { default: true });
const props = withDefaults(
  defineProps<{
    takes: CaptureTakes;
    of?: string;
    tag?: string;
    query?: string;
    selected?: string;
    loading?: boolean;
    words?: Record<string, string>;
  }>(),
  { of: 'all', tag: '', query: '', selected: '', loading: false, words: () => ({}) },
);
const emit = defineEmits<{ select: [take: string] }>();
const takes = props.takes;

interface Tile {
  take: string;
  kind: 'screenshot' | 'recording';
  status: string;
  label: string;
  baseLabel: string;
  title: string;
  tags: string[];
  favourite: boolean;
  createdAt: number;
  made: string;
  width: number;
  height: number;
  durationMs: number;
  bytes: number;
  session?: SessionTake;
  disk?: TakeEntry;
  preview: boolean;
  marksVersion: number;
}

const scrolling = (label: string) => /scroll/i.test(label);
const previewUrl = (item: Pick<Tile, 'take' | 'marksVersion'>) => {
  const base = mediaUrl(`take/${item.take}/preview`);
  return item.marksVersion > 0 ? `${base}?v=${item.marksVersion}` : base;
};

function matches(item: Tile): boolean {
  const words = props.query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length) {
    const haystack = [
      item.title,
      item.baseLabel,
      item.take,
      item.tags.join(' '),
      kindWords(item.kind),
      item.made,
      dateWords(item.createdAt),
      props.words[item.take] ?? '',
    ]
      .join(' ')
      .toLowerCase();
    if (!words.every((word) => haystack.includes(word))) return false;
  }
  if (props.tag) return item.tags.includes(props.tag);
  if (props.of === 'pictures') return item.kind === 'screenshot';
  if (props.of === 'videos') return item.kind === 'recording';
  if (props.of === 'scrolling') return scrolling(item.baseLabel);
  if (props.of === 'favourites') return item.favourite;
  return true;
}

const session = computed<Tile[]>(() =>
  props.takes.sessionTakes
    .map((item) => {
      const meta = detailsOf(item);
      return {
        take: item.take,
        kind: item.kind,
        status: item.status,
        baseLabel: item.label,
        label: meta.title || item.label,
        title: meta.title,
        tags: meta.tags,
        favourite: meta.favourite,
        createdAt: item.createdAt,
        made: '',
        width: item.width ?? 0,
        height: item.height ?? 0,
        durationMs: item.durationMs ?? 0,
        bytes: item.bytes ?? 0,
        session: item,
        preview: item.preview !== false,
        marksVersion: item.marksVersion ?? 0,
      };
    })
    .filter(matches),
);
const disk = computed<Tile[]>(() =>
  props.takes.diskTakes
    .filter((item) => !props.takes.sessionTakes.some((s) => s.take === item.take))
    .map((item) => {
      const meta = detailsOf(item);
      const baseLabel = item.label || (item.kind === 'screenshot' ? 'Screenshot' : 'Recording');
      return {
        take: item.take,
        kind: item.kind,
        status: item.status,
        baseLabel,
        label: meta.title || baseLabel,
        title: meta.title,
        tags: meta.tags,
        favourite: meta.favourite,
        createdAt: item.createdAt,
        made: item.made,
        width: item.width || 0,
        height: item.height || 0,
        durationMs: item.durationMs || 0,
        bytes: item.bytes || 0,
        disk: item,
        preview: item.preview === true,
        marksVersion: item.marksVersion ?? 0,
      };
    })
    .filter(matches),
);
const items = computed(() => [...session.value, ...disk.value]);
const shown = computed(() => items.value.length);
const allShown = computed(() => props.takes.sessionTakes.length + props.takes.diskTakes.length > 0);
const loading = computed(() => props.loading && !allShown.value);
const title = computed(() => {
  if (props.query.trim()) return 'Search';
  if (props.tag) return props.tag;
  return (
    {
      all: 'All captures',
      pictures: 'Pictures',
      videos: 'Videos',
      scrolling: 'Scrolling',
      favourites: 'Favourites',
      unsaved: 'Unsaved',
    }[props.of] ?? 'All captures'
  );
});

/* ── Virtual grid: only the tiles on screen are in the page ── */

const ROW = 156;
const OVERSCAN = 2;
const pane = useTemplateRef<HTMLElement>('pane');
const scrollTop = ref(0);
const size = reactive({ width: 0, height: 0 });

function measure() {
  const el = pane.value;
  if (!el) return;
  const box = el.getBoundingClientRect();
  size.width = el.clientWidth || box.width || 720;
  size.height = el.clientHeight || box.height || 480;
}
const cols = computed(() => Math.max(1, Math.floor((size.width || 720) / 156)));
const rowCount = computed(() => Math.max(1, Math.ceil(items.value.length / cols.value)));
const firstRow = computed(() => Math.max(0, Math.min(rowCount.value - 1, Math.floor(scrollTop.value / ROW) - OVERSCAN)));
const lastRow = computed(() => Math.min(rowCount.value, Math.ceil((scrollTop.value + (size.height || 480)) / ROW) + OVERSCAN));
const startIndex = computed(() => firstRow.value * cols.value);
const visible = computed(() => items.value.slice(startIndex.value, lastRow.value * cols.value));
const totalHeight = computed(() => rowCount.value * ROW);

function onScroll() {
  measure();
  scrollTop.value = pane.value?.scrollTop ?? 0;
}
let observer: ResizeObserver | undefined;
onMounted(() => {
  measure();
  if (typeof ResizeObserver !== 'undefined' && pane.value) {
    observer = new ResizeObserver(() => {
      measure();
      onScroll();
    });
    observer.observe(pane.value);
  }
  window.addEventListener('resize', onScroll);
});
onBeforeUnmount(() => {
  observer?.disconnect();
  window.removeEventListener('resize', onScroll);
});
watch(
  () => items.value.length,
  () => {
    if (pane.value) pane.value.scrollTop = Math.min(pane.value.scrollTop, Math.max(0, totalHeight.value - size.height));
    onScroll();
  },
);

/* ── Choosing, opening, discarding and navigating ── */

const picked = ref<Set<string>>(new Set());
let anchor = '';
watch(
  () => props.selected,
  (id) => {
    if (id && !picked.value.has(id)) picked.value = new Set([id]);
  },
  { immediate: true },
);
const isPicked = (take: string) => picked.value.has(take);

function pick(event: MouseEvent, item: Tile) {
  const idx = items.value.findIndex((t) => t.take === item.take);
  if (idx < 0) return;
  if (event.shiftKey && anchor) {
    const from = items.value.findIndex((t) => t.take === anchor);
    if (from >= 0) {
      const [a, b] = from <= idx ? [from, idx] : [idx, from];
      picked.value = new Set(items.value.slice(a, b + 1).map((t) => t.take));
    } else {
      picked.value = new Set([item.take]);
      anchor = item.take;
    }
  } else if (event.ctrlKey || event.metaKey) {
    const next = new Set(picked.value);
    if (next.has(item.take)) next.delete(item.take);
    else next.add(item.take);
    picked.value = next;
    anchor = item.take;
  } else {
    picked.value = new Set([item.take]);
    anchor = item.take;
  }
  if (picked.value.has(item.take)) emit('select', item.take);
  else if (props.selected === item.take) emit('select', [...picked.value].at(-1) ?? '');
}

function openItem(item: Tile) {
  if (item.session) takes.openTake(item.session);
  else if (item.disk) void takes.openRecoveredTake(item.disk);
}

function scrollToTake(index: number, take: string) {
  const row = Math.floor(index / cols.value);
  const top = row * ROW;
  const el = pane.value;
  if (el) {
    const view = el.clientHeight || size.height || 480;
    if (el.scrollTop > top) el.scrollTop = top;
    else if (el.scrollTop + view < top + ROW) el.scrollTop = Math.max(0, top + ROW - view);
    scrollTop.value = el.scrollTop;
  }
  void nextTick(() => {
    for (const button of pane.value?.querySelectorAll<HTMLElement>('.pick') ?? []) {
      if (button.dataset.take === take) {
        button.focus();
        break;
      }
    }
  });
}

function step(event: KeyboardEvent, item: Tile) {
  const idx = items.value.findIndex((t) => t.take === item.take);
  if (idx < 0) return;
  const key = event.key;
  if (key === 'ArrowLeft' || key === 'ArrowRight' || key === 'ArrowUp' || key === 'ArrowDown') {
    event.preventDefault();
    event.stopPropagation();
    let next = idx;
    if (key === 'ArrowLeft') next = idx - 1;
    else if (key === 'ArrowRight') next = idx + 1;
    else if (key === 'ArrowUp') next = idx - cols.value;
    else next = idx + cols.value;
    if (next < 0 || next >= items.value.length || next === idx) return;
    const target = items.value[next]!;
    if (event.shiftKey) {
      if (!anchor) anchor = item.take;
      const from = items.value.findIndex((t) => t.take === anchor);
      const [a, b] = from <= next ? [from, next] : [next, from];
      picked.value = new Set(items.value.slice(a, b + 1).map((t) => t.take));
      emit('select', target.take);
    } else if (event.ctrlKey || event.metaKey) {
      const more = new Set(picked.value);
      more.add(target.take);
      picked.value = more;
      anchor = target.take;
      emit('select', target.take);
    } else {
      picked.value = new Set([target.take]);
      anchor = target.take;
      emit('select', target.take);
    }
    scrollToTake(next, target.take);
  } else if (key === 'Delete') {
    event.preventDefault();
    event.stopPropagation();
    takes.askDiscard(item.take);
  }
}

/* ── Pictures, repairs and the More menu ── */

const failed = reactive(new Set<string>());
const menu = useTemplateRef<InstanceType<typeof ContextMenu>>('menu');
const markFailed = (take: string) => failed.add(take);
const damaged = (item: Tile) => failed.has(item.take) || props.takes.previewFailed.has(item.take);
const showPreview = (item: Tile) => item.preview && !failed.has(item.take);
const canRepair = (item: Tile) => props.takes.canPreview && damaged(item);
const needsRecover = (item: Tile) =>
  !item.session && !!item.disk && ['unsaved', 'recoverable', 'incomplete', 'partial'].includes(item.disk.status);

async function repair(item: Tile) {
  if (await takes.previewTake(item.take)) {
    failed.delete(item.take);
    takes.previewFailed.delete(item.take);
  }
}

function menuFor(item: Tile): MenuEntry[] {
  const entries: MenuEntry[] = [];
  if (canRepair(item)) entries.push({ label: 'Repair preview', icon: 'retry', run: () => void repair(item) });
  if (item.session || item.disk) {
    entries.push({
      label: 'Open',
      icon: item.kind === 'recording' ? 'play' : 'search',
      run: () => openItem(item),
    });
    entries.push({
      label: 'Copy',
      icon: 'copy',
      run: () => void takes.copyTake(item.take, item.kind === 'recording'),
    });
    entries.push({
      label: 'Save as…',
      icon: 'save',
      disabled: takes.savingTakes.has(item.take),
      run: () => void takes.saveTake(item.take),
    });
  }
  entries.push({ label: 'Discard', icon: 'trash', divide: entries.length > 0, run: () => takes.askDiscard(item.take) });
  return entries;
}

function showMore(event: MouseEvent, item: Tile) {
  menu.value?.show(event, menuFor(item));
}
</script>

<template>
  <section v-show="open" class="tray inbox" aria-label="Capture library" data-testid="recent-tray">
    <div class="tray-head row head">
      <h2 class="clip grow">{{ title }}</h2>
      <span class="muted num" role="status">{{ shown }}</span>
      <button
        v-if="takes.sessionTakes.some((t) => t.status !== 'saved')"
        type="button"
        class="btn quiet"
        data-testid="save-all"
        @click="takes.saveAllUnsaved"
      >
        Save all unsaved
      </button>
    </div>
    <p v-if="allShown && !loading" class="muted small info">
      Unsaved captures stay in QuireHut’s local cache until you save or discard them.
      <template v-if="takes.storageStatus?.freeBytes">
        · {{ bytes(takes.storageStatus.freeBytes) }} free on temporary drive
      </template>
    </p>
    <div ref="pane" class="scroll pane" @scroll.passive="onScroll">
      <EmptyScreen v-if="loading" kind="loading" sentence="Checking saved captures…" />
      <EmptyScreen
        v-else-if="!shown"
        :kind="takes.sessionTakes.length || takes.diskTakes.length ? 'nothing' : 'empty'"
        :sentence="takes.sessionTakes.length || takes.diskTakes.length ? 'No captures here.' : 'No captures yet.'"
        :detail="
          takes.sessionTakes.length || takes.diskTakes.length
            ? 'Choose another place or clear the search.'
            : 'Choose a tool above or New capture to take a picture or record your screen.'
        "
      />
      <div v-else class="grid-space" :style="{ height: totalHeight + 'px' }">
        <ul
          class="tray-list capture-grid"
          :style="{
            transform: `translateY(${firstRow * ROW}px)`,
            gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`,
          }"
        >
          <li
            v-for="item in visible"
            :key="item.take"
            class="tray-item capture-tile"
            :class="{ chosen: isPicked(item.take) }"
            :data-testid="`take-${item.take}`"
            @contextmenu.prevent="showMore($event, item)"
          >
            <button
              type="button"
              class="pick"
              :data-take="item.take"
              :aria-label="`Choose ${item.label}`"
              :aria-pressed="isPicked(item.take)"
              @click="pick($event, item)"
              @dblclick="openItem(item)"
              @keydown="step($event, item)"
              @keydown.enter.prevent.stop="openItem(item)"
            >
              <span class="thumb">
                <img
                  v-if="showPreview(item)"
                  :src="previewUrl(item)"
                  alt=""
                  loading="lazy"
                  decoding="async"
                  @error="markFailed(item.take)"
                />
                <span v-else class="mark" :class="[item.kind, { damaged: damaged(item) }]" aria-hidden="true">
                  <AppIcon
                    :name="
                      damaged(item) ? 'warning' : item.kind === 'recording' ? 'video' : scrolling(item.label) ? 'layers' : 'image'
                    "
                    :size="24"
                  />
                </span>
                <span v-if="item.kind === 'recording' && item.durationMs" class="length num">{{
                  duration(item.durationMs)
                }}</span>
              </span>
              <span class="tray-meta">
                <strong class="clip" :title="item.label">{{ item.label }}</strong>
                <span class="row facts">
                  <span class="pill" :class="item.status">{{ item.status }}</span>
                  <span v-if="item.width && item.height" class="muted num dims">{{ item.width }} × {{ item.height }}</span>
                  <span v-if="item.favourite" class="star" aria-label="Favourite"><AppIcon name="star" :size="12" /></span>
                </span>
              </span>
            </button>
            <div class="actions tile-actions">
              <button
                type="button"
                class="btn tile-btn"
                title="Copy"
                aria-label="Copy"
                @click.stop="takes.copyTake(item.take, item.kind === 'recording')"
              >
                <AppIcon name="copy" :size="14" /><span class="sr">Copy</span>
              </button>
              <button
                type="button"
                class="btn tile-btn"
                title="Save as…"
                aria-label="Save as…"
                :disabled="takes.savingTakes.has(item.take)"
                @click.stop="takes.saveTake(item.take)"
              >
                <AppIcon name="save" :size="14" /><span class="sr">Save…</span>
              </button>
              <button type="button" class="btn tile-btn" title="Open" aria-label="Open" @click.stop="openItem(item)">
                <AppIcon :name="item.kind === 'recording' ? 'play' : 'search'" :size="14" /><span class="sr">Open</span>
              </button>
              <button type="button" class="btn tile-btn" title="More" aria-label="More" @click.stop="showMore($event, item)">
                <AppIcon name="more" :size="14" /><span class="sr">More</span>
              </button>
            </div>
            <button v-if="needsRecover(item)" type="button" class="btn recover-tile" @click.stop="openItem(item)">Recover</button>
            <button v-if="canRepair(item)" type="button" class="btn repair" @click.stop="repair(item)">Repair</button>
          </li>
        </ul>
      </div>
    </div>
    <ContextMenu ref="menu" label="Capture actions" />
  </section>
</template>

<style scoped>
.inbox {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.head {
  min-height: 48px;
  padding: 4px 8px 4px 16px;
  gap: 6px;
  border-bottom: 1px solid var(--line);
}
h2 {
  font-size: 14px;
}
.pane {
  flex: 1;
  min-height: 0;
  padding: 8px;
}
.info {
  margin: 6px 16px 0;
  font-size: 12px;
  line-height: 1.45;
}
.grid-space {
  position: relative;
  min-height: 100%;
}
.capture-grid {
  position: absolute;
  inset: 0 0 auto;
  display: grid;
  gap: 8px;
  margin: 0;
  padding: 0;
  grid-auto-rows: 148px;
}
.capture-tile {
  position: relative;
  height: 148px;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--raised);
  transition:
    border-color var(--fast) var(--ease),
    background var(--fast) var(--ease);
}
.capture-tile:hover {
  border-color: var(--line-strong);
  background: var(--panel);
}
.capture-tile.chosen {
  border-color: var(--action);
  background: var(--tint);
}
.pick {
  display: grid;
  grid-template-rows: 100px minmax(0, 1fr);
  width: 100%;
  height: 100%;
  padding: 0;
  text-align: left;
  border-radius: inherit;
  color: inherit;
}
.pick:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: -2px;
}
.thumb {
  position: relative;
  display: grid;
  place-items: center;
  overflow: hidden;
  background: var(--stage);
  border-bottom: 1px solid var(--line);
}
.thumb img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}
.mark {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: var(--r-s);
  background: var(--panel);
  color: var(--action);
}
.mark.recording {
  background: var(--danger-tint);
  color: var(--danger);
}
.mark.damaged {
  color: var(--warn);
  background: var(--warn-tint);
}
.length {
  position: absolute;
  right: 5px;
  bottom: 5px;
  padding: 1px 5px;
  border-radius: var(--r-s);
  background: var(--panel);
  border: 1px solid var(--line);
  color: var(--ink);
  font-size: 11px;
  font-weight: 600;
}
.tray-meta {
  display: grid;
  align-content: center;
  gap: 3px;
  min-width: 0;
  padding: 5px 8px 6px;
}
.tray-meta strong {
  font-size: 12px;
  line-height: 1.25;
}
.facts {
  gap: 5px;
  font-size: 11px;
  min-width: 0;
}
.dims {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.star {
  display: inline-flex;
  color: var(--warn);
}
.pill {
  display: inline-block;
  padding: 1px 6px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  text-transform: capitalize;
  background: var(--sunken);
  color: var(--ink);
}
.pill.saved {
  background: var(--tint);
  color: var(--tint-ink);
}
.pill.unsaved,
.pill.recoverable {
  background: var(--warn-tint);
  color: var(--warn);
}
.pill.incomplete {
  background: var(--danger-tint);
  color: var(--danger);
}
.tile-actions {
  position: absolute;
  top: 5px;
  right: 5px;
  display: flex;
  gap: 2px;
  padding: 2px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--panel);
  box-shadow: var(--shadow-1);
  opacity: 0;
  pointer-events: none;
  transition: opacity var(--fast) var(--ease);
}
.capture-tile:hover .tile-actions,
.capture-tile:focus-within .tile-actions {
  opacity: 1;
  pointer-events: auto;
}
.tile-btn {
  min-width: 26px;
  min-height: 26px;
  padding: 0 5px;
  font-size: 11px;
  gap: 0;
}
.recover-tile,
.repair {
  position: absolute;
  top: 36px;
  left: 6px;
  min-height: 26px;
  padding: 0 8px;
  font-size: 11px;
  background: var(--panel);
}
.recover-tile {
  border-color: var(--action);
  color: var(--action);
}
.repair {
  left: auto;
  right: 6px;
  border-color: var(--warn);
  color: var(--warn);
}
.small {
  font-size: 12px;
}
@media (prefers-reduced-motion: reduce) {
  .capture-tile,
  .tile-actions {
    transition: none;
  }
}
</style>
