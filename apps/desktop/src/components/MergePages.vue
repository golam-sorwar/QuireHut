<script setup lang="ts">
/** Expanded per-file page picker for Merge PDF: toggle pages out/in and reorder pages inside each file. */
import { useSome } from '@/lib/some';
import { computed, onMounted, nextTick, onUnmounted, ref, shallowRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Session } from '@/bindings/Session';
import { call } from '@/lib/bridge';
import { plural } from '@/lib/format';
import {
  defaultSlots,
  includeAllSlots,
  movePageSlot,
  pageSelectionSummary,
  slotsForFile,
  togglePageSlot,
  type MergePageSlot,
} from '@/lib/mergePages';
import { forget } from '@/lib/tiles';
import AppIcon from './AppIcon.vue';
import TileSurface from './TileSurface.vue';

const props = defineProps<{ file: OpenedFile }>();
const selections = defineModel<Record<string, MergePageSlot[]>>('selections', { required: true });
const emit = defineEmits<{ collapse: [] }>();
const session = shallowRef<Session>();
const failed = ref(false);
const drag = ref<number | null>(null);
const slots = computed(() => slotsForFile(props.file, selections.value));
const shown = useSome(slots, 'end');
const summary = computed(() => pageSelectionSummary(props.file, selections.value[props.file.handle]));
let alive = true;

function close(s: Session) {
  forget(s.session);
  void call('close', { session: s.session }).catch(() => undefined);
}

onMounted(async () => {
  try {
    const s = await call('open', { handle: props.file.handle });
    // A user can collapse or remove a file while its preview is opening.
    if (!alive) close(s);
    else session.value = s;
  } catch {
    failed.value = true;
  }
});
onUnmounted(() => {
  alive = false;
  if (session.value) close(session.value);
});

function setSlots(next: MergePageSlot[]) {
  const { file } = props;
  const copy = { ...selections.value };
  if (!pageSelectionSummary(file, next).custom) delete copy[file.handle];
  else copy[file.handle] = next;
  selections.value = copy;
}

function move(from: number, to: number) {
  if (from === to || to < 0 || to >= slots.value.length) return;
  setSlots(movePageSlot(slots.value, from, to));
}

function pageSize(page: number) {
  const info = props.file.info;
  const p = info?.type === 'pdf' ? info.pages[page - 1] : undefined;
  return p && p.width > 0 && p.height > 0 ? p : { width: 595, height: 842 };
}

function thumbZoom(page: number) {
  const { width, height } = pageSize(page);
  return Math.min(82 / width, 106 / height);
}

function onCardKeydown(event: KeyboardEvent, index: number) {
  if (!event.altKey) return;
  const change = ['ArrowLeft', 'ArrowUp'].includes(event.key) ? -1 : ['ArrowRight', 'ArrowDown'].includes(event.key) ? 1 : 0;
  if (!change) return;
  event.preventDefault();
  const el = event.currentTarget as HTMLElement;
  const active = document.activeElement as HTMLElement | null;
  move(index, index + change);
  void nextTick(() => {
    if (active && el.contains(active) && !active.matches(':disabled')) active.focus();
    else el.querySelector('input')?.focus();
  });
}

function onDrop(to: number) {
  if (drag.value !== null) move(drag.value, to);
  drag.value = null;
}
</script>
<template>
  <section class="merge-pages" :aria-label="`Pages of ${file.name}`">
    <header class="file-head">
      <div class="grow title-wrap">
        <h3 class="clip" :title="file.name">{{ file.name }}</h3>
        <span class="muted num count">
          {{ summary.kept }} of {{ plural(summary.total, 'page') }} kept<template v-if="summary.reordered"> · reordered</template>
        </span>
      </div>
      <div class="row actions">
        <button v-if="summary.omitted > 0" type="button" class="btn quiet mini-btn" @click="setSlots(includeAllSlots(slots))">
          Keep all
        </button>
        <button v-if="summary.custom" type="button" class="btn quiet mini-btn" @click="setSlots(defaultSlots(summary.total))">
          Reset
        </button>
        <button type="button" class="btn quiet mini-btn" :aria-label="`Hide pages for ${file.name}`" @click="emit('collapse')">
          Hide
        </button>
      </div>
    </header>
    <p class="hint tip">Untick a page to leave it out. Use the arrows, drag, or press Alt + Left/Right to reorder pages.</p>
    <p v-if="failed" role="status" class="hint">Preview unavailable. Choose pages by number.</p>
    <ol class="page-grid" :aria-label="`Page order for ${file.name}`">
      <li
        v-for="(slot, idx) in shown"
        :key="slot.page"
        class="page-card"
        :class="{
          excluded: !slot.included,
          lifted: drag === idx,
        }"
        :draggable="summary.total > 1"
        @dragstart="drag = idx"
        @dragend="drag = null"
        @dragover.prevent
        @drop.stop.prevent="onDrop(idx)"
        @keydown="onCardKeydown($event, idx)"
      >
        <label class="card-pick">
          <span class="preview">
            <TileSurface
              v-if="session"
              :session="session.session"
              :version="session.version"
              :page="slot.page - 1"
              :width="pageSize(slot.page).width"
              :height="pageSize(slot.page).height"
              :zoom="thumbZoom(slot.page)"
              :label="`Page ${slot.page} of ${file.name}`"
            />
            <span v-else class="sheet-fallback num" aria-hidden="true">{{ slot.page }}</span>
            <span v-if="!slot.included" class="excluded-tag">Omitted</span>
          </span>
          <span class="pick-row">
            <input
              type="checkbox"
              :checked="slot.included"
              :aria-label="`Include page ${slot.page} of ${file.name}`"
              @change="setSlots(togglePageSlot(slots, idx))"
            />
            <span class="num">Page {{ slot.page }}</span>
          </span>
        </label>
        <div v-if="summary.total > 1" class="card-order" role="group" :aria-label="`Order for page ${slot.page}`">
          <button
            type="button"
            class="icon-btn order-btn"
            :disabled="idx === 0"
            :aria-label="`Move page ${slot.page} earlier in ${file.name}`"
            title="Move earlier"
            @click="move(idx, idx - 1)"
          >
            <AppIcon name="left" :size="15" />
          </button>
          <span class="pos num muted" :title="`Position ${idx + 1}`">{{ idx + 1 }}</span>
          <button
            type="button"
            class="icon-btn order-btn"
            :disabled="idx === summary.total - 1"
            :aria-label="`Move page ${slot.page} later in ${file.name}`"
            title="Move later"
            @click="move(idx, idx + 1)"
          >
            <AppIcon name="chevron" :size="15" />
          </button>
        </div>
      </li>
      <li v-if="shown.length < summary.total" ref="end" class="muted">{{ plural(summary.total - shown.length, 'more page') }}</li>
    </ol>
  </section>
</template>
<style scoped>
.merge-pages {
  display: grid;
  flex-shrink: 0;
  gap: 10px;
  padding: 14px 16px;
  border-radius: var(--r-l);
  border: 1px solid var(--line);
  background: var(--panel);
  min-width: 0;
}
.file-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 12px;
  min-width: 0;
}
.title-wrap {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 4px 10px;
  min-width: 0;
}
.count {
  font-size: 12.5px;
  white-space: nowrap;
}
.actions {
  gap: 4px;
  flex-shrink: 0;
}
.mini-btn {
  min-height: 28px;
  padding: 0 10px;
  font-size: 12.5px;
}
.tip {
  margin-top: -4px;
}
.page-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(112px, 1fr));
  gap: 10px;
  min-width: 0;
}
.page-card {
  display: grid;
  gap: 6px;
  padding: 8px;
  border-radius: var(--r);
  border: 1px solid var(--line);
  background: var(--panel);
  transition:
    border-color var(--fast),
    background var(--fast),
    opacity var(--fast);
  content-visibility: auto;
  contain-intrinsic-size: 112px 176px;
}
.page-card:hover {
  border-color: var(--line-strong);
}
.page-card.excluded {
  border-style: dashed;
  background: var(--sunken);
}
.page-card.excluded .preview {
  opacity: 0.45;
}
.page-card.lifted {
  opacity: 0.45;
}
.card-pick {
  display: grid;
  justify-items: center;
  gap: 6px;
  cursor: pointer;
}
.preview {
  position: relative;
  display: grid;
  place-items: center;
  width: 86px;
  height: 110px;
  border-radius: var(--r-s);
  background: var(--stage);
  overflow: hidden;
}
.preview :deep(.surface) {
  box-shadow: var(--shadow-1);
}
.sheet-fallback {
  display: grid;
  place-items: center;
  width: 68px;
  height: 92px;
  border-radius: 4px;
  border: 1px solid var(--line);
  background: var(--panel);
  color: var(--muted);
  font-size: 15px;
  font-weight: 600;
}
.excluded-tag {
  position: absolute;
  bottom: 6px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--panel);
  border: 1px solid var(--line-strong);
  color: var(--ink);
  font-size: 11px;
  font-weight: 600;
}
.pick-row {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 12.5px;
  font-weight: 550;
}
.card-order {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
  border-top: 1px solid var(--line);
  padding-top: 4px;
}
.order-btn {
  width: 26px;
  height: 26px;
  border-radius: var(--r-s);
}
.pos {
  font-size: 12px;
}
:global([data-theme='contrast']) .page-card.excluded {
  border-width: 2px;
  border-color: var(--line-strong);
}
</style>
