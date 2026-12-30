<script setup lang="ts">
/** Compact, accessible capture notification card that never steals focus or exposes file paths. */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { native, nativeCardAct } from '@/lib/bridge';
import { mediaUrl } from '@/lib/clip';
import type { IconName } from '@/lib/icons';
import {
  AUTO_CLOSE_MS,
  actionsFor,
  cardFromSearch,
  createTimer,
  formatCardDuration,
  isExpired,
  needsDiscardConfirm,
  pauseTimer,
  previewHandleFor,
  remainingMs,
  resumeTimer,
  type CardActionId,
  type CardItem,
  type CardTimer,
} from './card';

const props = withDefaults(
  defineProps<{
    item?: CardItem | null;
    autoCloseMs?: number;
  }>(),
  { item: null, autoCloseMs: AUTO_CLOSE_MS },
);

const emit = defineEmits<{
  act: [action: string, take: string];
  close: [take: string];
}>();

const card = ref<CardItem | null>(props.item ?? cardFromSearch(window.location.search));
const confirmingDiscard = ref(Boolean(card.value?.confirmingDiscard));
const thumbFailed = ref(false);
const timer = ref<CardTimer>(createTimer(Date.now(), props.autoCloseMs));
const timeLeft = ref(props.autoCloseMs);
const cardEl = ref<HTMLElement | null>(null);
const keepBtn = ref<HTMLButtonElement | null>(null);

let tickHandle: ReturnType<typeof setInterval> | undefined;
let stopEvent: (() => void) | undefined;

watch(
  () => props.item,
  (next) => {
    if (next) applyCard(next);
  },
);

const actions = computed(() => (card.value ? actionsFor(card.value.kind, card.value.availableActions) : []));
const kindLabel = computed(() => (card.value?.kind === 'video' ? 'Recording' : 'Picture'));
const durationLabel = computed(() => (card.value?.kind === 'video' ? formatCardDuration(card.value.durationMs) : ''));
const requiresConfirm = computed(() => (card.value ? needsDiscardConfirm(card.value) : false));
const isPaused = computed(() => timer.value.hovered || timer.value.focused);
const progressPct = computed(() => {
  const total = Math.max(1, props.autoCloseMs);
  return Math.min(100, Math.max(0, (timeLeft.value / total) * 100));
});
const thumbUrl = computed(() => {
  if (!card.value || thumbFailed.value) return null;
  const handle = previewHandleFor(card.value);
  return handle ? mediaUrl(handle) : null;
});

function iconFor(id: CardActionId): IconName {
  switch (id) {
    case 'copy':
      return 'copy';
    case 'save':
      return 'save';
    case 'mark':
      return 'pen';
    case 'pin':
      return 'pin';
    case 'text':
      return 'scan-text';
    case 'play':
      return 'play';
    case 'studio':
      return 'video';
    case 'gif':
      return 'image';
    case 'discard':
      return 'trash';
  }
}

function applyCard(next: CardItem) {
  const sameTake = card.value?.take === next.take;
  card.value = next;
  if (!sameTake) {
    thumbFailed.value = false;
    timer.value = createTimer(Date.now(), props.autoCloseMs);
    timeLeft.value = props.autoCloseMs;
    confirmingDiscard.value = Boolean(next.confirmingDiscard);
  } else if (next.confirmingDiscard !== undefined) {
    confirmingDiscard.value = next.confirmingDiscard;
  }
}

function syncTimerDisplay() {
  const now = Date.now();
  timeLeft.value = remainingMs(timer.value, now);
  if (card.value && isExpired(timer.value, now)) {
    stopClock();
    void closeCard();
  }
}

function startClock() {
  stopClock();
  tickHandle = setInterval(syncTimerDisplay, 200);
}

function stopClock() {
  if (tickHandle !== undefined) {
    clearInterval(tickHandle);
    tickHandle = undefined;
  }
}

async function sendAction(action: string, name?: string) {
  const current = card.value;
  if (!current) return;
  emit('act', action, current.take);
  await nativeCardAct({
    action,
    take: current.take,
    ...(current.token ? { token: current.token } : {}),
    ...(name ? { name } : {}),
  });
}

async function closeCard() {
  const current = card.value;
  if (!current) return;
  confirmingDiscard.value = false;
  emit('close', current.take);
  await nativeCardAct({
    action: 'close',
    take: current.take,
    ...(current.token ? { token: current.token } : {}),
  });
}

async function onAction(id: CardActionId) {
  if (!card.value) return;
  if (id === 'discard' && requiresConfirm.value && !confirmingDiscard.value) {
    confirmingDiscard.value = true;
    await nextTick();
    keepBtn.value?.focus();
    return;
  }
  if (id === 'discard' && requiresConfirm.value) {
    confirmingDiscard.value = false;
    await sendAction('discard', 'confirmed');
    return;
  }
  await sendAction(id);
}

function cancelDiscard() {
  confirmingDiscard.value = false;
}

function onPointerEnter() {
  timer.value = pauseTimer(timer.value, Date.now(), 'hover');
  timeLeft.value = remainingMs(timer.value, Date.now());
  void sendQuiet('hover');
}

function onPointerLeave() {
  timer.value = resumeTimer(timer.value, Date.now(), 'hover');
  timeLeft.value = remainingMs(timer.value, Date.now());
  void sendQuiet('leave');
}

function onFocusIn() {
  if (timer.value.focused) return;
  timer.value = pauseTimer(timer.value, Date.now(), 'focus');
  timeLeft.value = remainingMs(timer.value, Date.now());
  void sendQuiet('focus');
}

function onFocusOut(event: FocusEvent) {
  const next = event.relatedTarget as Node | null;
  if (next && cardEl.value?.contains(next)) return;
  timer.value = resumeTimer(timer.value, Date.now(), 'focus');
  timeLeft.value = remainingMs(timer.value, Date.now());
  void sendQuiet('blur');
}

async function sendQuiet(action: 'hover' | 'leave' | 'focus' | 'blur') {
  if (!card.value) return;
  await nativeCardAct({
    action,
    take: card.value.take,
    ...(card.value.token ? { token: card.value.token } : {}),
  });
}

function onKeyDown(event: KeyboardEvent) {
  if (event.key !== 'Escape') return;
  event.preventDefault();
  if (confirmingDiscard.value) {
    cancelDiscard();
    return;
  }
  void closeCard();
}

onMounted(async () => {
  startClock();
  if (!native) return;
  const { listen } = await import('@tauri-apps/api/event');
  stopEvent = await listen<CardItem>('card-update', (event) => {
    if (event.payload) applyCard(event.payload);
  });
});

onBeforeUnmount(() => {
  stopClock();
  stopEvent?.();
});
</script>

<template>
  <section
    v-if="card"
    ref="cardEl"
    class="card"
    role="region"
    :aria-label="`${kindLabel} ready: ${card.title}`"
    @pointerenter="onPointerEnter"
    @pointerleave="onPointerLeave"
    @focusin="onFocusIn"
    @focusout="onFocusOut"
    @keydown="onKeyDown"
  >
    <div class="top" data-tauri-drag-region>
      <div class="thumb" aria-hidden="true">
        <img v-if="thumbUrl" :src="thumbUrl" alt="" @error="thumbFailed = true" />
        <AppIcon v-else :name="card.kind === 'video' ? 'video' : 'image'" :size="20" />
      </div>

      <div class="meta" data-tauri-drag-region>
        <strong class="title">{{ card.title }}</strong>
        <span class="sub">
          {{ kindLabel }}
          <template v-if="durationLabel"> · {{ durationLabel }}</template>
        </span>
      </div>

      <button
        type="button"
        class="icon-btn close-btn"
        aria-label="Close card"
        title="Close card (keeps the take)"
        @click="closeCard"
      >
        <AppIcon name="close" :size="16" />
      </button>
    </div>

    <div v-if="confirmingDiscard" class="confirm" role="group" aria-label="Confirm discard">
      <span class="confirm-text">Discard this recording?</span>
      <div class="confirm-actions">
        <button ref="keepBtn" type="button" class="action-btn" @click="cancelDiscard">Keep</button>
        <button type="button" class="action-btn danger" @click="onAction('discard')">Discard</button>
      </div>
    </div>

    <div v-else class="actions" role="group" :aria-label="`${kindLabel} actions`">
      <button
        v-for="action in actions"
        :key="action.id"
        type="button"
        class="action-btn"
        :class="{ primary: action.primary, danger: action.danger }"
        :aria-label="action.label"
        :title="action.title"
        @click="onAction(action.id)"
      >
        <AppIcon :name="iconFor(action.id)" :size="14" />
        <span>{{ action.label }}</span>
      </button>
    </div>

    <div class="progress-track" aria-hidden="true">
      <div class="progress-bar" :class="{ paused: isPaused }" :style="{ width: `${progressPct}%` }" />
    </div>
  </section>
</template>

<style scoped>
.card {
  position: relative;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  gap: var(--gap-2);
  box-sizing: border-box;
  width: 100%;
  height: 100vh;
  min-height: 120px;
  padding: 10px 10px 12px;
  background: var(--panel);
  color: var(--ink);
  border: 1px solid var(--line);
  border-radius: var(--r);
  box-shadow: var(--shadow-2);
  font-family: var(--font);
  font-size: var(--text-s);
  overflow: hidden;
  user-select: none;
}

.top {
  display: flex;
  align-items: center;
  gap: var(--gap-2);
  min-width: 0;
}

.thumb {
  display: grid;
  place-items: center;
  flex: none;
  width: 68px;
  height: 46px;
  border-radius: var(--r-s);
  background: var(--sunken);
  color: var(--muted);
  border: 1px solid var(--line);
  overflow: hidden;
}

.thumb img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.meta {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.title {
  font-size: var(--text);
  font-weight: 600;
  line-height: 1.25;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sub {
  color: var(--muted);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.icon-btn {
  display: inline-grid;
  place-items: center;
  flex: none;
  width: 26px;
  height: 26px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: var(--r-s);
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}

.icon-btn:hover {
  background: var(--sunken);
  color: var(--ink);
}

.actions,
.confirm {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-wrap: wrap;
}

.confirm {
  justify-content: space-between;
  gap: var(--gap-2);
  padding: 4px 6px;
  border-radius: var(--r-s);
  background: var(--danger-tint);
}

.confirm-text {
  color: var(--danger);
  font-weight: 500;
  white-space: nowrap;
}

.confirm-actions {
  display: flex;
  align-items: center;
  gap: 4px;
}

.action-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 28px;
  padding: 0 7px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--raised);
  color: var(--ink);
  font: inherit;
  font-size: 11px;
  font-weight: 500;
  cursor: pointer;
  white-space: nowrap;
  transition:
    border-color var(--fast) var(--ease),
    background-color var(--fast) var(--ease);
}

.action-btn:hover {
  border-color: var(--line-strong);
  background: var(--sunken);
}

.action-btn.primary {
  background: var(--action);
  border-color: var(--action);
  color: var(--on-action);
}

.action-btn.primary:hover {
  background: var(--action-hover);
  border-color: var(--action-hover);
}

.action-btn.danger {
  color: var(--danger);
  border-color: var(--danger);
  background: var(--raised);
}

.action-btn.danger:hover {
  background: var(--danger-tint);
}

.icon-btn:focus-visible,
.action-btn:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 1px;
}

.progress-track {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 3px;
  background: var(--sunken);
}

.progress-bar {
  height: 100%;
  background: var(--action);
  transition: width 200ms linear;
}

.progress-bar.paused {
  background: var(--line-strong);
}
</style>
