<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';

/** Shows the level of the sound that is really coming from the chosen audio tracks. */
const props = withDefaults(
  defineProps<{
    active?: boolean;
    stream?: MediaStream | null;
    level?: number | null;
    label?: string;
  }>(),
  { active: false, stream: null, level: null, label: 'Sound level' },
);

const BARS = 12;
const measured = ref(0);
const hasAudio = ref(false);
let context: AudioContext | null = null;
let source: MediaStreamAudioSourceNode | null = null;
let frame = 0;

const value = computed(() => {
  if (props.level !== null && props.level !== undefined) {
    const v = Number(props.level);
    return Number.isFinite(v) ? Math.max(0, Math.min(1, v)) : 0;
  }
  return props.active && hasAudio.value ? measured.value : 0;
});
const percent = computed(() => Math.round(value.value * 100));
const title = computed(() =>
  !props.active ? 'No sound is being recorded' : hasAudio.value || props.level != null ? 'Sound level' : 'No sound source',
);

function stop() {
  if (frame && typeof cancelAnimationFrame === 'function') cancelAnimationFrame(frame);
  frame = 0;
  try {
    source?.disconnect();
  } catch {
    // Already disconnected.
  }
  source = null;
  const running = context;
  context = null;
  if (running) void running.close().catch(() => undefined);
  measured.value = 0;
}

function sample() {
  if (!context || !source) return;
  let analyser: AnalyserNode;
  try {
    analyser = context.createAnalyser();
    analyser.fftSize = 256;
    source.connect(analyser);
  } catch {
    stop();
    return;
  }
  const data = new Uint8Array(256);
  const read = () => {
    if (!context || !source) return;
    try {
      analyser.getByteTimeDomainData(data);
      let sum = 0;
      for (const v of data) {
        const n = (v - 128) / 128;
        sum += n * n;
      }
      measured.value = Math.min(1, Math.sqrt(sum / data.length) * 2.5);
      if (typeof requestAnimationFrame === 'function') frame = requestAnimationFrame(read);
    } catch {
      stop();
    }
  };
  read();
}

function start() {
  stop();
  const tracks = props.stream?.getAudioTracks?.() ?? [];
  hasAudio.value = tracks.length > 0;
  if (!props.active || !tracks.length) return;
  if (typeof AudioContext === 'undefined') return;
  try {
    context = new AudioContext();
    const stream = props.stream ?? new MediaStream(tracks);
    source = context.createMediaStreamSource(stream);
    void context.resume().catch(() => undefined);
    sample();
  } catch {
    stop();
  }
}

watch([() => props.active, () => props.stream], () => start(), { immediate: true });
onBeforeUnmount(stop);

const lit = (index: number) => index < Math.ceil(value.value * BARS);
</script>

<template>
  <span
    class="sound-meter"
    role="meter"
    data-testid="sound-meter"
    :aria-label="label"
    aria-valuemin="0"
    aria-valuemax="100"
    :aria-valuenow="percent"
    :title="title"
    :data-active="active ? 'true' : 'false'"
  >
    <i v-for="n in BARS" :key="n" :class="{ on: lit(n - 1) }" aria-hidden="true" />
  </span>
</template>

<style scoped>
.sound-meter {
  display: inline-flex;
  align-items: flex-end;
  gap: 2px;
  height: 18px;
  min-width: 46px;
  flex: none;
}
.sound-meter i {
  display: block;
  width: 3px;
  height: 30%;
  border-radius: 2px;
  background: var(--line-strong);
  opacity: 0.55;
  transition:
    height var(--fast) var(--ease),
    background var(--fast) var(--ease),
    opacity var(--fast) var(--ease);
}
.sound-meter i:nth-child(2n) {
  height: 45%;
}
.sound-meter i:nth-child(3n) {
  height: 60%;
}
.sound-meter i:nth-child(4n) {
  height: 80%;
}
.sound-meter i:nth-child(5n) {
  height: 100%;
}
.sound-meter i.on {
  background: var(--action);
  opacity: 1;
}
@media (prefers-reduced-motion: reduce) {
  .sound-meter i {
    transition: none;
  }
}
</style>
