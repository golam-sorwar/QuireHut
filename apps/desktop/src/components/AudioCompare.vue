<script setup lang="ts">
import { computed, onBeforeUnmount, ref, useTemplateRef, type VNode } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { brief, type Shown } from '@/lib/clip';
import { decibels, matchLevels, referenceSettings, sampleLevels, type SampleLevels } from '@/lib/audioStudio';
import { boundary } from '@/lib/clipTimeline';

const props = defineProps<{ file: OpenedFile; sample: Shown; at: number; settings: Record<string, unknown> }>();
const emit = defineEmits<{ play: []; failed: [] }>();
const dry = ref<Shown | null>(null);
const a = useTemplateRef<HTMLAudioElement>('a');
const b = useTemplateRef<HTMLAudioElement>('b');
const original = ref(false);
const levelsA = ref<SampleLevels | null>(null);
const levelsB = ref<SampleLevels | null>(null);
const busy = ref(false);
const message = ref('');
const matched = ref(false);
const current = computed(() => (original.value ? levelsA.value : levelsB.value));
const peak = computed(() => (current.value ? Math.max(...current.value.blocks) : 0));
const playhead = ref(0);
const active = ref(false);
const level = computed(() => (active.value ? (current.value?.blocks[Math.floor(playhead.value * 20)] ?? 0) : peak.value));
let live = true;
let job = '';
let frame = 0;
let version = 0;
let volume = 1;

function pause() {
  for (const player of [a.value, b.value]) if (player && !player.paused) player.pause();
  active.value = false;
  cancelAnimationFrame(frame);
}
defineExpose({ pause });
function follow(player: HTMLAudioElement | null) {
  if (!player) return;
  emit('play');
  active.value = true;
  cancelAnimationFrame(frame);
  function update() {
    if (!live || !player || player.paused) {
      active.value = false;
      return;
    }
    playhead.value = player.currentTime;
    frame = requestAnimationFrame(update);
  }
  update();
}
function unload({ el }: VNode) {
  const player = el as HTMLAudioElement;
  player.removeAttribute('src');
  player.load();
}
async function measure(sample: Shown) {
  if (!sample.handle) return null;
  try {
    return sampleLevels(await call('lookAtMedia', { handle: sample.handle, ask: { look: 'levels' } }));
  } catch {
    return null;
  }
}
const measured = measure(props.sample).then((result) => {
  if (live) levelsB.value = result;
});
function cancel() {
  version++;
  if (job) void call('cancel', { job }).catch(() => undefined);
  job = '';
  busy.value = false;
}
function close() {
  pause();
  cancel();
  if (dry.value && b.value) b.value.volume = volume;
  const previous = dry.value;
  dry.value = null;
  previous?.release();
  original.value = false;
  matched.value = false;
  message.value = '';
}
onBeforeUnmount(() => {
  live = false;
  close();
});
async function compare() {
  if (busy.value || !b.value) return;
  pause();
  message.value = '';
  busy.value = true;
  const mine = ++version;
  let reference: Shown | null = null;
  try {
    // Render only on explicit request. The main sample stays available if this fails.
    reference = await brief(
      props.file,
      {
        op: 'media',
        format: 'wav',
        settings: referenceSettings(props.settings, props.at),
      },
      [],
      (id) => {
        if (mine === version) job = id;
        else void call('cancel', { job: id }).catch(() => undefined);
      },
    );
    if (mine !== version) return;
    job = '';
    const [result] = await Promise.all([measure(reference), measured]);
    if (mine !== version || !b.value) return;
    levelsA.value = result;
    volume = b.value.volume;
    dry.value = reference;
    reference = null;
  } catch {
    if (mine === version) message.value = 'The comparison could not be prepared. You can still play the processed sample.';
  } finally {
    reference?.release();
    if (mine === version) {
      job = '';
      busy.value = false;
    }
  }
}
function match() {
  if (!a.value || !b.value) return;
  const gains = matchLevels(levelsA.value?.rms ?? 0, levelsB.value?.rms ?? 0);
  if (!gains) {
    a.value.volume = volume;
    message.value = 'Level matching is unavailable for a silent or unmeasured sample.';
    return;
  }
  a.value.volume = volume * gains[0];
  b.value.volume = volume * gains[1];
  matched.value = true;
  verify();
}
function verify() {
  if (!matched.value || !a.value || !b.value) return;
  const first = a.value.volume * (levelsA.value?.rms ?? 0);
  const second = b.value.volume * (levelsB.value?.rms ?? 0);
  if (Math.abs(first - second) > 0.00001) {
    matched.value = false;
    message.value = 'Playback levels differ. Reopen the comparison to match them.';
  }
}
function listen(before: boolean) {
  const player = before ? a.value : b.value;
  const previous = original.value ? a.value : b.value;
  if (!player || !previous) return;
  const at = previous.ended ? 0 : previous.currentTime;
  const muted = previous.muted;
  pause();
  player.muted = muted;
  player.currentTime = at;
  original.value = before;
  void player.play().catch(() => {
    if (live && before === original.value) message.value = 'Press Play on the audio player to listen.';
  });
}
</script>

<template>
  <div class="compare">
    <audio
      v-show="!original"
      ref="b"
      :src="sample.url"
      controls
      preload="metadata"
      aria-label="Sample of the result"
      @error="emit('failed')"
      @play="follow(b)"
      @volumechange="verify"
      @vue:before-unmount="unload"
    />
    <audio
      v-if="dry"
      v-show="original"
      ref="a"
      :src="dry.url"
      controls
      preload="metadata"
      aria-label="Original excerpt"
      @loadedmetadata="match"
      @error="
        close();
        message = 'The original excerpt could not be played.';
      "
      @volumechange="verify"
      @play="follow(a)"
      @vue:before-unmount="unload"
    />
    <template v-if="current">
      <div class="meter num">
        <span>{{ original ? 'Original' : 'Processed' }} peak</span>
        <meter min="0" max="1" :value="level" aria-label="Decoded sample peak" :aria-valuetext="decibels(level)" />
        <strong>{{ decibels(peak) }}</strong>
      </div>
      <p v-if="peak >= 32767 / 32768" class="warning hint" role="status">This excerpt reaches full scale. Listen for clipping.</p>
    </template>
    <div v-if="dry" role="group" aria-label="Compare the same range" class="row">
      <button type="button" class="btn quiet" :aria-pressed="original" @click="listen(true)">Original</button>
      <button type="button" class="btn quiet" :aria-pressed="!original" @click="listen(false)">Processed</button>
      <button type="button" class="link" @click="close">Done</button>
    </div>
    <button v-else-if="busy" type="button" class="link start" @click="cancel">Cancel comparison</button>
    <button v-else type="button" class="link start" @click="compare">Compare from {{ boundary(at) }}</button>
    <p v-if="matched" class="hint">RMS matched for listening. Peaks show the decoded sample before matching.</p>
    <p v-if="message" class="hint" role="status">{{ message }}</p>
  </div>
</template>
<style scoped>
.compare {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
}
audio {
  width: 100%;
}
.meter {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  font-size: 12px;
}
meter {
  flex: 1;
  min-width: 56px;
  accent-color: var(--action);
}
button[aria-pressed='true'] {
  color: var(--tint-ink);
  background: var(--tint);
  border-color: var(--action);
}
.warning {
  color: var(--warn);
}
</style>
