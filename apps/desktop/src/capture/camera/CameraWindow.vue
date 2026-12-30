<script setup lang="ts">
/** Compact frameless camera preview window that degrades calmly when a camera is missing, refused or unplugged. */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import {
  CAMERA_CORNERS,
  CAMERA_SIZES,
  CAMERA_SIZE_ORDER,
  DEFAULT_CAMERA_CONFIG,
  cameraChunkErrorOutcome,
  describeCameraStatus,
  type CameraConfig,
  type CameraCorner,
  type CameraShape,
  type CameraSize,
  type CameraStatus,
} from './camera';

const SIZE_LABELS: Record<CameraSize, string> = {
  s: 'S',
  m: 'M',
  l: 'L',
  xl: 'XL',
};

const SIZE_NAMES: Record<CameraSize, string> = {
  s: 'Small',
  m: 'Medium',
  l: 'Large',
  xl: 'Extra large',
};

const CORNER_LABELS: Record<CameraCorner, string> = {
  'top-left': 'top left',
  'top-right': 'top right',
  'bottom-left': 'bottom left',
  'bottom-right': 'bottom right',
};

const props = withDefaults(
  defineProps<{
    config?: CameraConfig;
    status?: CameraStatus;
    recordingMain?: boolean;
  }>(),
  {
    config: () => ({ ...DEFAULT_CAMERA_CONFIG }),
    status: 'idle',
    recordingMain: false,
  },
);

const emit = defineEmits<{
  'update:config': [config: CameraConfig];
  close: [];
}>();

const localConfig = ref<CameraConfig>({ ...props.config });
const runtimeStatus = ref<CameraStatus | null>(null);
const noticeOverride = ref<string | null>(null);
const mediaUnavailable = ref(false);
const hasLiveStream = ref(false);
const videoEl = ref<HTMLVideoElement | null>(null);

let activeStream: MediaStream | null = null;
let disposed = false;

watch(
  () => props.config,
  (next) => {
    localConfig.value = { ...next };
  },
  { deep: true },
);

watch(
  () => props.status,
  (next) => {
    runtimeStatus.value = null;
    noticeOverride.value = null;
    if (next === 'refused' || next === 'unplugged') {
      stopStream();
    }
  },
);

const effectiveStatus = computed<CameraStatus>(() => runtimeStatus.value ?? props.status);
const sizePx = computed(() => CAMERA_SIZES[localConfig.value.size]);
const frameStyle = computed(() => ({
  width: `${sizePx.value}px`,
  height: `${sizePx.value}px`,
}));
const showNotice = computed(
  () => effectiveStatus.value === 'refused' || effectiveStatus.value === 'unplugged' || noticeOverride.value !== null,
);
const noticeMessage = computed(() => noticeOverride.value ?? describeCameraStatus(effectiveStatus.value));
const placeholderText = computed(() => {
  if (effectiveStatus.value === 'refused') return 'Camera refused';
  if (effectiveStatus.value === 'unplugged') return 'Camera unplugged';
  if (mediaUnavailable.value) return 'Camera unavailable';
  return describeCameraStatus(effectiveStatus.value);
});

function updateConfig(patch: Partial<CameraConfig>) {
  const next: CameraConfig = { ...localConfig.value, ...patch };
  localConfig.value = next;
  emit('update:config', next);
}

function setShape(shape: CameraShape) {
  updateConfig({ shape });
}

function setSize(size: CameraSize) {
  updateConfig({ size });
}

function setCorner(corner: CameraCorner) {
  updateConfig({ corner });
}

function toggleMirror() {
  updateConfig({ mirror: !localConfig.value.mirror });
}

function closeWindow() {
  emit('close');
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault();
    closeWindow();
  }
}

function handleTrackEnded() {
  const outcome = cameraChunkErrorOutcome(props.recordingMain);
  if (outcome.stopCamera) {
    stopStream();
  }
  runtimeStatus.value = 'unplugged';
  noticeOverride.value = outcome.message;
}

function stopStream() {
  if (activeStream) {
    for (const track of activeStream.getTracks()) {
      track.removeEventListener('ended', handleTrackEnded);
      track.stop();
    }
    activeStream = null;
  }
  hasLiveStream.value = false;
  if (videoEl.value) {
    videoEl.value.srcObject = null;
  }
}

function classifyCameraError(error: unknown): CameraStatus {
  const name = error && typeof error === 'object' && 'name' in error ? String(error.name) : '';
  if (name === 'NotAllowedError' || name === 'PermissionDeniedError' || name === 'SecurityError') {
    return 'refused';
  }
  return 'unplugged';
}

async function startPreview() {
  if (props.status === 'refused' || props.status === 'unplugged') return;

  let mediaDevices: MediaDevices | undefined;
  try {
    mediaDevices = typeof navigator !== 'undefined' ? navigator.mediaDevices : undefined;
  } catch {
    mediaUnavailable.value = true;
    return;
  }

  if (!mediaDevices || typeof mediaDevices.getUserMedia !== 'function') {
    mediaUnavailable.value = true;
    return;
  }

  try {
    const stream = await mediaDevices.getUserMedia({ video: true, audio: false });
    if (disposed) {
      for (const track of stream.getTracks()) track.stop();
      return;
    }
    activeStream = stream;
    for (const track of stream.getVideoTracks()) {
      track.addEventListener('ended', handleTrackEnded);
    }
    hasLiveStream.value = true;
    if (videoEl.value) {
      videoEl.value.srcObject = stream;
      await Promise.resolve(videoEl.value.play?.()).catch(() => undefined);
    }
    if (!props.recordingMain) {
      runtimeStatus.value = 'ready';
    }
  } catch (error) {
    if (disposed) return;
    stopStream();
    const nextStatus = classifyCameraError(error);
    runtimeStatus.value = nextStatus;
    if (props.recordingMain) {
      noticeOverride.value = cameraChunkErrorOutcome(true).message;
    } else {
      noticeOverride.value = describeCameraStatus(nextStatus);
    }
  }
}

onMounted(() => {
  void startPreview();
});

onBeforeUnmount(() => {
  disposed = true;
  stopStream();
});
</script>

<template>
  <section
    class="camera-window"
    :class="[`shape-${localConfig.shape}`, `size-${localConfig.size}`]"
    role="region"
    aria-label="Camera preview"
    @keydown="onKeydown"
  >
    <div class="frame" :class="localConfig.shape" :style="frameStyle" data-tauri-drag-region>
      <video
        ref="videoEl"
        class="video"
        :class="{ mirrored: localConfig.mirror, hidden: !hasLiveStream }"
        autoplay
        muted
        playsinline
      />

      <div v-if="!hasLiveStream" class="placeholder">
        <AppIcon :name="showNotice ? 'warning' : 'video'" :size="20" />
        <span class="placeholder-label">{{ placeholderText }}</span>
      </div>

      <span v-if="effectiveStatus === 'recording'" class="rec-dot" aria-label="Recording" />

      <button type="button" class="close-btn" aria-label="Close camera preview" title="Close camera preview" @click="closeWindow">
        <AppIcon name="close" :size="14" />
      </button>
    </div>

    <p v-if="showNotice" class="notice" role="status" aria-live="polite">
      {{ noticeMessage }}
    </p>

    <div class="controls" role="toolbar" aria-label="Camera controls">
      <div class="group" role="group" aria-label="Frame shape">
        <button
          type="button"
          class="ctrl-btn"
          :class="{ active: localConfig.shape === 'round' }"
          aria-label="Round camera frame"
          :aria-pressed="localConfig.shape === 'round'"
          title="Round frame"
          @click="setShape('round')"
        >
          <AppIcon name="ellipse" :size="14" />
        </button>
        <button
          type="button"
          class="ctrl-btn"
          :class="{ active: localConfig.shape === 'square' }"
          aria-label="Square camera frame"
          :aria-pressed="localConfig.shape === 'square'"
          title="Square frame"
          @click="setShape('square')"
        >
          <AppIcon name="rect" :size="14" />
        </button>
      </div>

      <div class="group" role="group" aria-label="Camera size">
        <button
          v-for="size in CAMERA_SIZE_ORDER"
          :key="size"
          type="button"
          class="ctrl-btn size-btn"
          :class="{ active: localConfig.size === size }"
          :aria-label="`${SIZE_NAMES[size]} camera size (${CAMERA_SIZES[size]} px)`"
          :aria-pressed="localConfig.size === size"
          :title="`${SIZE_NAMES[size]} (${CAMERA_SIZES[size]} px)`"
          @click="setSize(size)"
        >
          {{ SIZE_LABELS[size] }}
        </button>
      </div>

      <button
        type="button"
        class="ctrl-btn"
        :class="{ active: localConfig.mirror }"
        aria-label="Mirror camera preview"
        :aria-pressed="localConfig.mirror"
        title="Mirror preview"
        @click="toggleMirror"
      >
        <AppIcon name="flip-h" :size="14" />
      </button>

      <div class="corners" role="group" aria-label="Camera corner">
        <button
          v-for="corner in CAMERA_CORNERS"
          :key="corner"
          type="button"
          class="corner-btn"
          :class="[corner, { active: localConfig.corner === corner }]"
          :aria-label="`Place camera in ${CORNER_LABELS[corner]} corner`"
          :aria-pressed="localConfig.corner === corner"
          :title="`Move to ${CORNER_LABELS[corner]} corner`"
          @click="setCorner(corner)"
        >
          <span class="corner-dot" aria-hidden="true" />
        </button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.camera-window {
  display: inline-flex;
  flex-direction: column;
  align-items: center;
  gap: var(--gap-2);
  padding: var(--gap-2);
  background: transparent;
  color: var(--ink);
  font-family: var(--font);
  font-size: var(--text-s);
  user-select: none;
  box-sizing: border-box;
  max-width: 100%;
}

.frame {
  position: relative;
  display: grid;
  place-items: center;
  overflow: hidden;
  background: var(--sunken);
  border: 2px solid var(--line-strong);
  box-shadow: var(--shadow-2);
  transition:
    width var(--slow) var(--ease),
    height var(--slow) var(--ease),
    border-radius var(--fast) var(--ease);
}

.frame.round {
  border-radius: 9999px;
}

.frame.square {
  border-radius: var(--r);
}

.video {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.video.mirrored {
  transform: scaleX(-1);
}

.video.hidden {
  display: none;
}

.placeholder {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--gap-1);
  padding: var(--gap-2);
  text-align: center;
  color: var(--muted);
}

.placeholder-label {
  font-size: 11px;
  line-height: 1.25;
}

.rec-dot {
  position: absolute;
  top: 10px;
  left: 10px;
  width: 8px;
  height: 8px;
  border-radius: 9999px;
  background: var(--danger);
  border: 1px solid var(--panel);
}

.close-btn {
  position: absolute;
  top: 8px;
  right: 8px;
  display: inline-grid;
  place-items: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 1px solid var(--line);
  border-radius: 9999px;
  background: var(--panel);
  color: var(--ink);
  cursor: pointer;
  box-shadow: var(--shadow-1);
  transition:
    background-color var(--fast) var(--ease),
    border-color var(--fast) var(--ease);
}

.close-btn:hover {
  background: var(--raised);
  border-color: var(--line-strong);
}

.notice {
  margin: 0;
  max-width: 260px;
  padding: 6px 10px;
  border: 1px solid var(--warn);
  border-radius: var(--r-s);
  background: var(--warn-tint);
  color: var(--warn);
  font-size: 11px;
  line-height: 1.35;
  text-align: center;
}

.controls {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  justify-content: center;
  gap: var(--gap-1);
  padding: 4px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
  box-shadow: var(--shadow-2);
}

.group {
  display: inline-flex;
  align-items: center;
  gap: 2px;
}

.ctrl-btn {
  display: inline-grid;
  place-items: center;
  min-width: 26px;
  height: 26px;
  padding: 0 5px;
  border: 1px solid transparent;
  border-radius: var(--r-s);
  background: transparent;
  color: var(--ink);
  font: inherit;
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
  transition:
    background-color var(--fast) var(--ease),
    border-color var(--fast) var(--ease),
    color var(--fast) var(--ease);
}

.ctrl-btn:hover {
  background: var(--sunken);
}

.ctrl-btn.active {
  background: var(--tint);
  color: var(--tint-ink);
  border-color: var(--line-strong);
}

.corners {
  display: grid;
  grid-template-columns: repeat(2, 12px);
  grid-template-rows: repeat(2, 12px);
  gap: 2px;
  padding: 1px;
}

.corner-btn {
  display: inline-grid;
  place-items: center;
  width: 12px;
  height: 12px;
  padding: 0;
  border: 1px solid var(--line-strong);
  border-radius: 3px;
  background: var(--raised);
  cursor: pointer;
}

.corner-btn.active {
  background: var(--action);
  border-color: var(--action);
}

.corner-dot {
  width: 4px;
  height: 4px;
  border-radius: 9999px;
  background: transparent;
}

.corner-btn.active .corner-dot {
  background: var(--on-action);
}

.close-btn:focus-visible,
.ctrl-btn:focus-visible,
.corner-btn:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 1px;
}
</style>
