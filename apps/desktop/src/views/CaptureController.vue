<script setup lang="ts">
/** Compact, draggable, always-on-top recording bar synchronized with the main Capture & Record session. */
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { nativeCaptureControl, nativeCaptureState, onCaptureState, type CaptureSessionSnapshot } from '@/lib/bridge';
import { duration } from '@/lib/capture';

const state = ref<CaptureSessionSnapshot>({
  phase: 'idle',
  elapsedMs: 0,
  bytes: 0,
  micOn: false,
  micMuted: false,
  computerAudio: 'off',
  cameraOn: false,
  drawMode: false,
  sourceLabel: '',
  controllerOpen: true,
  excludedFromCapture: false,
});
const confirmingDiscard = ref(false);
let stopListen: (() => void) | undefined;

const active = computed(() => state.value.phase === 'recording' || state.value.phase === 'paused');
const statusLabel = computed(() => {
  if (state.value.phase === 'recording') return 'Recording';
  if (state.value.phase === 'paused') return 'Paused';
  if (state.value.phase === 'countdown') return 'Starting…';
  if (state.value.phase === 'saving') return 'Saving…';
  return 'Ready';
});

async function send(action: string) {
  confirmingDiscard.value = false;
  await nativeCaptureControl(action, state.value.sessionId);
}

onMounted(async () => {
  const current = await nativeCaptureState();
  if (current) state.value = current;
  stopListen = await onCaptureState((next) => {
    state.value = next;
    if (next.phase !== 'recording' && next.phase !== 'paused') confirmingDiscard.value = false;
  });
});

onBeforeUnmount(() => {
  stopListen?.();
});
</script>

<template>
  <div class="bar" data-tauri-drag-region role="region" aria-label="Recording controls">
    <div class="status" data-tauri-drag-region>
      <span class="dot" :class="state.phase" aria-hidden="true" />
      <strong class="phase" role="status" aria-live="polite">{{ statusLabel }}</strong>
      <span class="timer num" role="timer" aria-label="Elapsed recording time">{{ duration(state.elapsedMs) }}</span>
    </div>

    <div v-if="confirmingDiscard" class="controls" role="group" aria-label="Confirm discard">
      <span class="confirm-text">Discard take?</span>
      <button type="button" class="ctrl danger" aria-label="Discard" title="Discard this recording" @click="send('discard')">
        <AppIcon name="trash" :size="18" />
      </button>
      <button type="button" class="ctrl" aria-label="Keep" title="Keep this recording" @click="confirmingDiscard = false">
        <AppIcon name="undo" :size="18" />
      </button>
    </div>

    <div v-else class="controls" role="group" aria-label="Recording actions">
      <button
        v-if="state.micOn"
        type="button"
        class="ctrl"
        :class="{ active: !state.micMuted }"
        :aria-pressed="!state.micMuted"
        :aria-label="state.micMuted ? 'Unmute' : 'Mute'"
        :title="state.micMuted ? 'Unmute microphone' : 'Mute microphone'"
        @click="send('toggle-mic')"
      >
        <AppIcon :name="state.micMuted ? 'mic-off' : 'mic'" :size="18" />
      </button>
      <button
        v-if="active"
        type="button"
        class="ctrl"
        aria-label="Bookmark"
        title="Add a bookmark at the current time"
        @click="send('bookmark')"
      >
        <AppIcon name="bookmark" :size="18" />
      </button>
      <button
        v-if="state.phase === 'recording'"
        type="button"
        class="ctrl"
        aria-label="Pause"
        title="Pause the recording"
        @click="send('pause')"
      >
        <AppIcon name="pause" :size="18" />
      </button>
      <button
        v-else-if="state.phase === 'paused'"
        type="button"
        class="ctrl primary"
        aria-label="Resume"
        title="Resume the recording"
        @click="send('resume')"
      >
        <AppIcon name="play" :size="18" />
      </button>
      <button
        v-if="active"
        type="button"
        class="ctrl danger"
        aria-label="Stop"
        title="Stop and keep the recording"
        @click="send('stop')"
      >
        <AppIcon name="stop" :size="18" />
      </button>
      <button
        v-if="active"
        type="button"
        class="ctrl"
        aria-label="Discard"
        title="Discard this recording"
        @click="confirmingDiscard = true"
      >
        <AppIcon name="trash" :size="18" />
      </button>
    </div>
  </div>
</template>

<style scoped>
.bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  height: 100vh;
  padding: 0 12px;
  background: var(--panel);
  color: var(--ink);
  border: 1px solid var(--line);
  border-radius: var(--r);
  user-select: none;
  font-size: 13px;
}
.status {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}
.dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: var(--muted);
  flex: none;
}
.dot.recording {
  background: var(--danger);
}
.dot.paused {
  background: var(--warn);
}
.phase {
  font-weight: 600;
  white-space: nowrap;
}
.timer {
  color: var(--muted);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.controls {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: none;
}
.ctrl {
  display: inline-grid;
  place-items: center;
  flex: none;
  width: 32px;
  height: 32px;
  padding: 0;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--raised);
  color: var(--ink);
  cursor: pointer;
}
.ctrl:hover {
  border-color: var(--line-strong);
}
.ctrl.primary {
  background: var(--action);
  color: var(--on-action);
  border-color: var(--action);
}
.ctrl.active {
  background: var(--tint);
  color: var(--tint-ink);
  border-color: var(--action);
}
.ctrl.danger {
  background: var(--danger);
  color: #fff;
  border-color: var(--danger);
}
.confirm-text {
  font-size: 12px;
  color: var(--muted);
  white-space: nowrap;
}
</style>
