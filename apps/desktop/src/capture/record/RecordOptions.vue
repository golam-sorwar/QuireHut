<script setup lang="ts">
import { ref } from 'vue';
import { native, nativeCaptureController } from '@/lib/bridge';
import { duration, RECORDING_PRESETS, type CapabilityNote, type Host, type Sink } from '@/lib/capture';
import { useCaptureSession } from '../session';
import ToggleSwitch from '@/components/ToggleSwitch.vue';

type Can = { picture: string; record: string; microphone: string; sound: string; area: string };

const props = defineProps<{
  host?: Host;
  sink?: Sink;
  can: Can;
  estMbMin: number;
  unavailableNotes: CapabilityNote[];
}>();
const emit = defineEmits<{ record: [] }>();

const session = useCaptureSession(props.host, props.sink);
const {
  rec,
  presetId,
  activePreset,
  microphone,
  computer,
  onlyArea,
  recordCountdown,
  timedStopSeconds,
  useFloatingController,
  minimizeOnRecord,
  running,
} = session;
const moreRecordSettings = ref(false);
</script>

<template>
  <div class="stack side">
    <template v-if="!running">
      <h2>Preset</h2>
      <label class="stack">
        Quality &amp; framing
        <select v-model="presetId" class="select" data-testid="record-preset">
          <option v-for="p in RECORDING_PRESETS" :key="p.id" :value="p.id">{{ p.name }} — {{ p.summary }}</option>
        </select>
      </label>
      <p class="muted small num">Planned: {{ activePreset.aspect }} · {{ activePreset.fps }} fps · ~{{ estMbMin }} MB/min</p>

      <h2>Audio &amp; scope</h2>
      <ToggleSwitch
        v-if="!can.area"
        v-model="onlyArea"
        label="Record only an area"
        hint="You draw the area after choosing what to share."
        :disabled="running"
      />
      <ToggleSwitch
        v-if="!can.sound"
        v-model="computer"
        label="Record computer sound"
        hint="The system’s chooser must be asked to share the sound too."
        :disabled="running"
      />
      <ToggleSwitch v-if="!can.microphone" v-model="microphone" label="Record the microphone" :disabled="running" />

      <details
        :open="moreRecordSettings"
        class="disclosure"
        @toggle="moreRecordSettings = ($event.target as HTMLDetailsElement).open"
      >
        <summary>More settings</summary>
        <div class="stack more-body">
          <label class="stack">
            Countdown before recording
            <select v-model.number="recordCountdown" class="select" data-testid="record-countdown">
              <option :value="0">Off</option>
              <option :value="3">3 seconds</option>
              <option :value="5">5 seconds</option>
              <option :value="10">10 seconds</option>
            </select>
          </label>
          <label class="stack">
            Timed stop
            <select v-model.number="timedStopSeconds" class="select">
              <option :value="0">Manual stop</option>
              <option :value="60">1 minute</option>
              <option :value="300">5 minutes</option>
              <option :value="900">15 minutes</option>
              <option :value="1800">30 minutes</option>
            </select>
          </label>
          <ToggleSwitch
            v-if="native"
            v-model="useFloatingController"
            label="Show floating recording bar"
            hint="Always on top so you can pause or stop from another app. Window protection is requested where supported; verify on your system before relying on invisibility."
          />
          <ToggleSwitch
            v-if="native"
            v-model="minimizeOnRecord"
            label="Minimize QuireHut when recording starts"
            hint="Only minimizes after the floating bar opens so Stop stays reachable."
          />
        </div>
      </details>

      <button type="button" class="btn primary" data-testid="record-start" :disabled="!!can.record" @click="emit('record')">
        Start recording
      </button>

      <p class="muted small">
        Recordings stream in bounded pieces to local temporary storage and stay recoverable if QuireHut closes before you save.
      </p>

      <details v-if="unavailableNotes.length" class="disclosure" data-testid="record-capabilities">
        <summary>Available on this device</summary>
        <ul class="cap-list">
          <li v-for="n in unavailableNotes" :key="n.id">
            <strong>{{ n.label }}:</strong> {{ n.reason }}
            <span v-if="n.alternative" class="muted"> {{ n.alternative }}</span>
          </li>
        </ul>
      </details>
    </template>

    <template v-else>
      <h2>Recording in progress</h2>
      <p class="muted">
        Use Pause, Resume or Stop here, from the floating bar, or from the Capture menu. Stop always keeps what was recorded.
      </p>
      <button
        v-if="native && !useFloatingController"
        type="button"
        class="btn"
        @click="
          useFloatingController = true;
          nativeCaptureController(true);
        "
      >
        Show floating bar
      </button>
      <div v-if="rec.bookmarks.length" class="stack">
        <strong>Bookmarks</strong>
        <ul class="cap-list">
          <li v-for="(bm, i) in rec.bookmarks" :key="i" class="num">Mark {{ i + 1 }} · {{ duration(bm) }}</li>
        </ul>
      </div>
    </template>
  </div>
</template>

<style scoped>
.disclosure {
  padding: 8px 10px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--sunken);
  font-size: 12px;
}
.disclosure summary {
  cursor: pointer;
  font-weight: 600;
  color: var(--ink);
}
.more-body {
  margin-top: 10px;
}
.cap-list {
  margin: 8px 0 0;
  padding-inline-start: 16px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.small {
  font-size: 12px;
}
.side h2 {
  margin: 8px 0 0;
  font-size: 13px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--muted);
}
.side h2:first-child {
  margin-top: 0;
}
</style>
