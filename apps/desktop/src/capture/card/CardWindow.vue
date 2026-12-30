<script setup lang="ts">
/** The small card for a new picture. The program closes it after the time in Settings, and waits while it is in use. */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { native, nativeCardAct } from '@/lib/bridge';
import { mediaUrl } from '@/lib/clip';
import { CARD_ACTIONS, cardFromSearch, type CardItem } from './card';

const card = ref<CardItem | null>(cardFromSearch(window.location.search));
const el = ref<HTMLElement | null>(null);
const thumbFailed = ref(false);
const version = ref(0);
const busy = ref(false);
const problem = ref('');
const size = computed(() => (card.value?.width && card.value.height ? `${card.value.width} × ${card.value.height}` : ''));

let focused = false;
let stopEvent: (() => void) | undefined;
let stopMarks: (() => void) | undefined;

const tell = (action: string) => (card.value ? nativeCardAct({ action, take: card.value.take }) : Promise.resolve(false));

async function act(action: string, name: string) {
  if (busy.value) return;
  busy.value = true;
  problem.value = '';
  if (!(await tell(action))) problem.value = `${name} did not work. The picture is still in the library.`;
  busy.value = false;
}

function onFocusIn() {
  if (focused) return;
  focused = true;
  void tell('focus');
}

function onFocusOut(event: FocusEvent) {
  if (el.value?.contains(event.relatedTarget as Node | null)) return;
  focused = false;
  void tell('blur');
}

onMounted(async () => {
  if (!native) return;
  const { listen } = await import('@tauri-apps/api/event');
  stopEvent = await listen<CardItem>('card-update', ({ payload }) => {
    if (payload.take !== card.value?.take) {
      thumbFailed.value = false;
      problem.value = '';
    }
    card.value = payload;
  });
  stopMarks = await listen<string>('capture-marks', ({ payload }) => {
    if (payload !== card.value?.take) return;
    thumbFailed.value = false;
    version.value++;
  });
});
onBeforeUnmount(() => {
  stopEvent?.();
  stopMarks?.();
});
</script>

<template>
  <section
    v-if="card"
    ref="el"
    class="card"
    :aria-label="`Picture ready: ${card.title}`"
    @pointerenter="tell('hover')"
    @pointerleave="tell('leave')"
    @focusin="onFocusIn"
    @focusout="onFocusOut"
    @keydown.esc.prevent="tell('close')"
  >
    <div class="top" data-tauri-drag-region>
      <div class="thumb" aria-hidden="true">
        <img
          v-if="!thumbFailed"
          :key="version"
          :src="mediaUrl(`take/${card.take}/preview`) + (version ? `?v=${version}` : '')"
          alt=""
          @error="thumbFailed = true"
        />
        <AppIcon v-else name="image" :size="20" />
      </div>
      <div class="meta" data-tauri-drag-region>
        <strong class="title">{{ card.title }}</strong>
        <span v-if="problem" class="problem" role="alert">{{ problem }}</span>
        <span v-else class="sub">{{ size }}</span>
      </div>
      <button
        type="button"
        class="icon-btn"
        aria-label="Close card"
        title="Close card. The picture stays in the library"
        @click="tell('close')"
      >
        <AppIcon name="close" :size="16" />
      </button>
    </div>
    <div class="actions" role="group" aria-label="Picture actions">
      <button
        v-for="action in CARD_ACTIONS"
        :key="action.id"
        type="button"
        class="action-btn"
        :class="{ primary: action.primary, danger: action.danger }"
        :title="action.title"
        :disabled="busy"
        @click="act(action.id, action.label)"
      >
        <AppIcon :name="action.icon" :size="14" />
        <span>{{ action.label }}</span>
      </button>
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

.problem {
  color: var(--danger);
  line-height: 1.3;
}

.actions {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-wrap: wrap;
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
</style>
