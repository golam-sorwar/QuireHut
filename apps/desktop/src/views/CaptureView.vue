<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import ToolShell from '@/components/ToolShell.vue';
import InspectOptions from '@/capture/inspect/InspectOptions.vue';
import InspectStage from '@/capture/inspect/InspectStage.vue';
import RecentTray from '@/capture/library/RecentTray.vue';
import RecordOptions from '@/capture/record/RecordOptions.vue';
import RecordStage from '@/capture/record/RecordStage.vue';
import ShotOptions from '@/capture/shot/ShotOptions.vue';
import ShotStage, { type ShotSource } from '@/capture/shot/ShotStage.vue';
import { useCaptureSession } from '@/capture/session';
import { useTakes } from '@/capture/takes';
import {
  native,
  nativeCaptureCapabilities,
  nativeCaptureMonitors,
  type NativeCaptureCapabilities,
  type NativeMonitor,
} from '@/lib/bridge';
import {
  application,
  describeCapabilities,
  estimatedMbPerMinute,
  registerCaptureOwner,
  support,
  webview,
  type Host,
  type Sink,
} from '@/lib/capture';
import { activeId, unsaved } from '@/lib/store';

type Mode = 'screenshot' | 'record' | 'inspect';

const props = defineProps<{
  id: string;
  files?: OpenedFile[];
  values?: Record<string, string>;
  host?: Host;
  sink?: Sink;
}>();

const host = props.host ?? webview();
const sink = props.sink ?? application;
const can = support(host);

const initialMode = (): Mode => {
  if (props.files?.length) return 'inspect';
  const v = props.values?.mode;
  if (v === 'record' || v === 'inspect' || v === 'screenshot') return v;
  return 'screenshot';
};
const mode = ref<Mode>(initialMode());

const nativeCaps = ref<NativeCaptureCapabilities | null>(null);
const monitors = ref<NativeMonitor[]>([]);
const capabilityNotes = computed(() => describeCapabilities(host, nativeCaps.value));
const unavailableNotes = computed(() => capabilityNotes.value.filter((n) => n.status !== 'available'));

/* ── Screenshot options ── */

const shotSource = ref<ShotSource>('area');
const selectedDisplay = ref(1);
const delay = ref(0);
const includePointer = ref(false);
const includeShadow = ref(true);
const hideWindowOnShot = ref(true);
const autoCopyShot = ref(false);
const exportFormat = ref<'png' | 'jpeg' | 'webp'>('png');
const exportQuality = ref(90);
const canTakeShot = computed(() => !can.picture || !!nativeCaps.value?.nativeScreenshot);

/* ── Shared session and takes ── */

const session = useCaptureSession(props.host, props.sink);
const { rec, activePreset, microphone, computer, running, dropping, recordingSaved, dropRecording } = session;
const estMbMin = computed(() =>
  estimatedMbPerMinute(
    activePreset.value.videoBitsPerSecond,
    (microphone.value && !can.microphone ? 1 : 0) + (computer.value && !can.sound ? 1 : 0),
  ),
);

const recentOpen = ref(false);
const shotStage = useTemplateRef<InstanceType<typeof ShotStage>>('shotStage');
const recordStage = useTemplateRef<InstanceType<typeof RecordStage>>('recordStage');
const inspectStage = useTemplateRef<InstanceType<typeof InspectStage>>('inspectStage');

const takes = useTakes(sink, session, {
  openInspect: (file, take, alreadySaved) => inspectStage.value?.show(file, take, alreadySaved),
  openRecording: (take, file, saved, details) => recordStage.value?.showRecording(take, file, saved, details),
  setInspectMode: () => {
    mode.value = 'inspect';
  },
  closeTray: () => {
    recentOpen.value = false;
  },
  forgetPicture: (take) => inspectStage.value?.forgetTake(take),
  markPictureSaved: (take) => inspectStage.value?.markSaved(take),
  pictureCanvas: (take) => inspectStage.value?.canvasFor(take) ?? null,
});

const showPicture = (file: OpenedFile, take?: string, alreadySaved = false) => inspectStage.value?.show(file, take, alreadySaved);

/* ── Lifecycle & authoritative session action routing ── */

function handleCaptureAction(action: string) {
  if (session.handleAction(action)) return;
  if (action === 'take-screenshot') {
    mode.value = 'screenshot';
    void shotStage.value?.shoot();
  } else if (action === 'capture-area') {
    mode.value = 'screenshot';
    shotSource.value = 'area';
    void shotStage.value?.shoot();
  } else if (action === 'start-recording' || action === 'toggle-recording') {
    mode.value = 'record';
    if (!running.value) recordStage.value?.record();
  }
}

let stopActionListen: (() => void) | undefined;

onMounted(async () => {
  stopActionListen = registerCaptureOwner(props.id, handleCaptureAction, {
    session: () => rec.sessionId,
    live: () => running.value,
    visible: () => activeId.value === props.id,
  });
  if (native) {
    nativeCaps.value = await nativeCaptureCapabilities();
    monitors.value = await nativeCaptureMonitors();
  }
  void takes.refreshStorage();
});

unsaved.set(
  props.id,
  () =>
    running.value ||
    (rec.phase === 'done' && !recordingSaved.value) ||
    takes.sessionTakes.some((t) => t.status !== 'saved') ||
    (!!inspectStage.value?.picture?.take && !inspectStage.value.pictureSaved),
);

onBeforeUnmount(() => {
  stopActionListen?.();
  for (const t of takes.sessionTakes) {
    if (t.status === 'saved' && !takes.handed.has(t.take)) {
      void sink.drop(t.take).catch(() => undefined);
    }
  }
});
</script>

<template>
  <ToolShell title="Capture & Record" summary="Take screenshots, record your screen, or inspect and annotate pictures">
    <div class="top-bar fit-760">
      <SegmentedControl
        v-model="mode"
        label="Capture mode"
        named
        :options="[
          { value: 'screenshot', label: 'Screenshot', icon: 'image' },
          { value: 'record', label: 'Record video', icon: 'video' },
          { value: 'inspect', label: 'Inspect & annotate', icon: 'highlight' },
        ]"
      />
      <div class="row">
        <p class="summary-strip" data-testid="status-summary">
          <template v-if="mode === 'screenshot'">
            <span>{{ shotSource === 'area' ? 'Area' : shotSource === 'window' ? 'Window' : 'Display' }}</span>
            <span aria-hidden="true">·</span>
            <span>{{ delay ? `${delay} s delay` : 'Immediate' }}</span>
            <span aria-hidden="true">·</span>
            <span>{{ exportFormat.toUpperCase() }}</span>
          </template>
          <template v-else-if="mode === 'record'">
            <span>{{ activePreset.name }} ({{ activePreset.summary }})</span>
            <span aria-hidden="true">·</span>
            <span>Mic {{ microphone && !can.microphone ? 'on' : 'off' }}</span>
            <span aria-hidden="true">·</span>
            <span>Computer audio {{ computer && !can.sound ? 'on' : 'off' }}</span>
            <span aria-hidden="true">·</span>
            <span class="num">~{{ estMbMin }} MB/min</span>
          </template>
          <template v-else>
            <span v-if="inspectStage?.picture"
              >{{ inspectStage.picture.file.name }} · {{ inspectStage.picture.full[0] }} ×
              {{ inspectStage.picture.full[1] }} px</span
            >
            <span v-else>No picture open</span>
          </template>
        </p>
        <button
          type="button"
          class="btn"
          :aria-label="takes.unsavedCount ? `Recent captures, ${takes.unsavedCount} not saved` : 'Recent captures'"
          title="Recent captures"
          data-testid="recent-toggle"
          :aria-expanded="recentOpen"
          @click="recentOpen = !recentOpen"
        >
          <AppIcon name="history" :size="18" /><span class="bar-word">Recent captures</span
          ><span v-if="takes.unsavedCount" class="badge num">{{ takes.unsavedCount }}</span>
        </button>
      </div>
    </div>
    <RecentTray v-model:open="recentOpen" :takes="takes" />

    <!-- ── SCREENSHOT STAGE ── -->
    <ShotStage
      ref="shotStage"
      v-show="mode === 'screenshot'"
      :host="host"
      :sink="sink"
      :can="can"
      :native-caps="nativeCaps"
      :shot-source="shotSource"
      :selected-display="selectedDisplay"
      :delay="delay"
      :include-pointer="includePointer"
      :include-shadow="includeShadow"
      :hide-window-on-shot="hideWindowOnShot"
      :auto-copy-shot="autoCopyShot"
      :can-take-shot="canTakeShot"
      :takes="takes"
      :show="showPicture"
      @inspect="mode = 'inspect'"
    />

    <!-- ── RECORD VIDEO STAGE ── -->
    <RecordStage
      ref="recordStage"
      v-show="mode === 'record'"
      :id="props.id"
      :host="props.host"
      :sink="props.sink"
      :can="can"
      :takes="takes"
      @record-mode="mode = 'record'"
    />

    <!-- ── INSPECT & ANNOTATE STAGE ── -->
    <InspectStage
      ref="inspectStage"
      v-show="mode === 'inspect'"
      :sink="sink"
      :takes="takes"
      :export-format="exportFormat"
      :export-quality="exportQuality"
      :files="props.files"
      @inspect="mode = 'inspect'"
    />

    <!-- ── RIGHT INSPECTOR ── -->
    <template #side>
      <!-- SCREENSHOT INSPECTOR -->
      <ShotOptions
        v-show="mode === 'screenshot'"
        v-model:shot-source="shotSource"
        v-model:selected-display="selectedDisplay"
        v-model:delay="delay"
        v-model:include-pointer="includePointer"
        v-model:include-shadow="includeShadow"
        v-model:hide-window-on-shot="hideWindowOnShot"
        v-model:auto-copy-shot="autoCopyShot"
        v-model:export-format="exportFormat"
        :monitors="monitors"
        :native-caps="nativeCaps"
        :unavailable-notes="unavailableNotes"
        :can-take-shot="canTakeShot"
        :shooting="!!shotStage?.shooting"
        @shoot="shotStage?.shoot()"
      />

      <!-- RECORD VIDEO INSPECTOR -->
      <RecordOptions
        v-show="mode === 'record'"
        :host="props.host"
        :sink="props.sink"
        :can="can"
        :est-mb-min="estMbMin"
        :unavailable-notes="unavailableNotes"
        @record="recordStage?.record()"
      />

      <!-- INSPECT & ANNOTATE INSPECTOR -->
      <InspectOptions
        v-if="inspectStage"
        v-show="mode === 'inspect'"
        :inspect="inspectStage.inspect"
        :takes="takes"
        @capture-again="mode = 'screenshot'"
      />
    </template>
  </ToolShell>

  <ModalDialog v-if="dropping" title="Discard this recording?" @close="dropping = false">
    <p class="muted">What was recorded so far will be deleted.</p>
    <div class="actions">
      <button type="button" class="btn danger" @click="dropRecording">Discard it</button>
      <button type="button" class="btn primary" autofocus @click="dropping = false">Keep recording</button>
    </div>
  </ModalDialog>
  <ModalDialog v-if="takes.discardTarget" title="Discard this capture?" @close="takes.discardTarget = null">
    <p class="muted">Only this capture is deleted. Other unsaved captures stay where they are.</p>
    <div class="actions">
      <button type="button" class="btn danger" @click="takes.confirmDiscardTarget">Discard it</button>
      <button type="button" class="btn primary" autofocus @click="takes.discardTarget = null">Keep it</button>
    </div>
  </ModalDialog>
</template>

<style scoped>
.top-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 16px;
  flex: none;
}
.summary-strip {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin: 0;
  font-size: 12px;
  color: var(--muted);
}
.badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 18px;
  margin-inline-start: 6px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--tint);
  color: var(--tint-ink);
  font-size: 11px;
  font-weight: 600;
}
</style>
