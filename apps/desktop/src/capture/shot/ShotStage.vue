<script lang="ts">
export type ShotSource = 'area' | 'window' | 'display';
</script>
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, toRef } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { AppError, native, nativeCaptureShot, type NativeCaptureCapabilities } from '@/lib/bridge';
import { mediaProblem, overlayProblem, takePicture, type Host, type Screen, type Sink } from '@/lib/capture';
import { createStitchStream, type StitchResult, type StitchStream } from '@/lib/stitch';
import { notify, report, settings } from '@/lib/store';
import type { CaptureTakes } from '../takes';

type Can = { picture: string; record: string; microphone: string; sound: string; area: string };

const props = defineProps<{
  host: Host;
  sink: Sink;
  can: Can;
  nativeCaps: NativeCaptureCapabilities | null;
  shotSource: ShotSource;
  selectedDisplay: number;
  delay: number;
  includePointer: boolean;
  includeShadow: boolean;
  hideWindowOnShot: boolean;
  autoCopyShot: boolean;
  canTakeShot: boolean;
  takes: CaptureTakes;
  show: (file: OpenedFile, take?: string, alreadySaved?: boolean) => Promise<void> | void;
}>();
const emit = defineEmits<{ inspect: [] }>();

const host = props.host;
const sink = props.sink;
const takes = props.takes;
const nativeCaps = toRef(props, 'nativeCaps');
const shotSource = toRef(props, 'shotSource');
const selectedDisplay = toRef(props, 'selectedDisplay');
const delay = toRef(props, 'delay');
const includePointer = toRef(props, 'includePointer');
const includeShadow = toRef(props, 'includeShadow');
const hideWindowOnShot = toRef(props, 'hideWindowOnShot');
const autoCopyShot = toRef(props, 'autoCopyShot');
const canTakeShot = toRef(props, 'canTakeShot');

const shooting = ref(false);
const countdown = ref(0);
const shotProblem = ref('');
let abandon = false;
let gone = false;

async function shoot() {
  if (shooting.value) return;
  shooting.value = true;
  abandon = false;
  shotProblem.value = '';
  let refused = '';
  let wait = delay.value;
  try {
    if (nativeCaps.value?.nativeScreenshot && native) {
      if (delay.value > 0 && shotSource.value !== 'display') {
        for (let left = delay.value; left > 0 && !abandon && !gone; left--) {
          countdown.value = left;
          await new Promise((ok) => setTimeout(ok, 1000));
        }
        countdown.value = 0;
        if (abandon || gone) return;
      }
      const res = await nativeCaptureShot({
        mode: shotSource.value,
        display: shotSource.value === 'display' ? selectedDisplay.value : undefined,
        includePointer: includePointer.value,
        includeShadow: includeShadow.value,
        hideWindow: hideWindowOnShot.value,
        delaySeconds: shotSource.value === 'display' ? delay.value : 0,
        label: `Screenshot (${shotSource.value})`,
      }).catch((e) => {
        if (!(e instanceof AppError) || e.info.code !== 'permissionDenied') throw e;
        refused = overlayProblem('permission');
        return null;
      });
      if (gone || (!res && !refused)) return;
      if (res) {
        takes.registerTake({
          take: res.take,
          kind: 'screenshot',
          file: res.file,
          status: 'unsaved',
          createdAt: Date.now(),
          width: res.width,
          height: res.height,
          bytes: res.bytes,
          label: `Screenshot (${shotSource.value})`,
        });
        await props.show(res.file, res.take, false);
        emit('inspect');
        if (autoCopyShot.value) void takes.copyTake(res.take, false);
        return;
      }
      notify('Using the system picker', refused);
      if (shotSource.value !== 'display') wait = 0;
    }

    const shot = await takePicture(
      host,
      sink,
      wait,
      (left) => (countdown.value = left),
      () => abandon || gone,
    );
    if (!shot) return;
    if (gone) return void sink.drop(shot.take);
    const windowTitle = shotSource.value === 'window' && settings.capture.storeTitles ? shot.label : undefined;
    takes.registerTake({
      take: shot.take,
      kind: 'screenshot',
      file: shot.file,
      status: 'unsaved',
      createdAt: Date.now(),
      label: `Screenshot (${shotSource.value})`,
      ...(windowTitle ? { title: windowTitle } : {}),
    });
    await props.show(shot.file, shot.take, false);
    emit('inspect');
    if (autoCopyShot.value) void takes.copyTake(shot.take, false);
  } catch (e) {
    const ours = typeof e === 'object' && e !== null && 'info' in e;
    if (refused)
      shotProblem.value =
        'No picture was taken. Allow QuireHut under System Settings → Privacy & Security → Screen & System Audio Recording, then open QuireHut again.';
    else if (ours) report(e);
    else shotProblem.value = mediaProblem(e, 'screen');
  } finally {
    countdown.value = 0;
    shooting.value = false;
  }
}

/* ── Guided scrolling screenshot (reuses one permitted stream, supports split export) ── */

const scrollActive = ref(false);
const scrollCount = ref(0);
const scrollPreview = ref<StitchResult | null>(null);
const scrollWorking = ref(false);
const scrollNote = ref('');
const scrollAmbiguous = computed(() => scrollPreview.value?.seams.some((seam) => seam.ambiguous) ?? false);
let scrollStream: MediaStream | null = null;
let scrollScreen: Screen | null = null;
let scrollStitch: StitchStream | null = null;

function releaseScrollStream() {
  scrollScreen?.close();
  scrollStream?.getTracks().forEach((t) => t.stop());
  scrollScreen = null;
  scrollStream = null;
}

function startScrolling() {
  releaseScrollStream();
  scrollStitch?.release();
  scrollStitch = createStitchStream();
  scrollActive.value = true;
  scrollCount.value = 0;
  scrollPreview.value = null;
  scrollNote.value =
    'Capture the first view of the page, then scroll down and add each next frame without re-picking the window.';
}

async function addScrollFrame() {
  if (scrollWorking.value || !canTakeShot.value) return;
  scrollWorking.value = true;
  shotProblem.value = '';
  try {
    if (!scrollScreen || !scrollStream || scrollStream.getTracks().some((t) => t.readyState === 'ended')) {
      releaseScrollStream();
      scrollStream = await host.devices!.getDisplayMedia!({ video: true, audio: false });
      scrollScreen = await host.see(scrollStream);
    }
    const pngBytes = await scrollScreen.png();
    const bitmap = await createImageBitmap(new Blob([new Uint8Array(pngBytes)], { type: 'image/png' }));
    try {
      const canvas = document.createElement('canvas');
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
      const ctx = canvas.getContext('2d');
      if (!ctx || !scrollStitch) return;
      ctx.drawImage(bitmap, 0, 0);
      const pixels = ctx.getImageData(0, 0, bitmap.width, bitmap.height);
      scrollStitch.add({ width: bitmap.width, height: bitmap.height, data: new Uint8ClampedArray(pixels.data) });
      scrollCount.value = scrollStitch.count();
      scrollPreview.value = scrollStitch.preview();
      scrollNote.value = scrollPreview.value.truncated
        ? 'Single-image height limit reached. Finish to export ordered split parts without losing rows.'
        : `${scrollCount.value} frame${scrollCount.value === 1 ? '' : 's'} · ${scrollPreview.value.height} px tall`;
    } finally {
      bitmap.close();
    }
  } catch (e) {
    releaseScrollStream();
    const ours = typeof e === 'object' && e !== null && 'info' in e;
    if (ours) report(e);
    else shotProblem.value = mediaProblem(e, 'screen');
  } finally {
    scrollWorking.value = false;
  }
}

function undoScrollFrame() {
  if (!scrollStitch?.undo()) return;
  scrollCount.value = scrollStitch.count();
  scrollPreview.value = scrollCount.value ? scrollStitch.preview() : null;
}

function cancelScrolling() {
  releaseScrollStream();
  scrollStitch?.release();
  scrollStitch = null;
  scrollActive.value = false;
  scrollCount.value = 0;
  scrollPreview.value = null;
  scrollNote.value = '';
}

async function saveStitchedPart(part: StitchResult, label: string): Promise<{ take: string; file: OpenedFile } | null> {
  const c = document.createElement('canvas');
  c.width = part.width;
  c.height = part.height;
  const ctx = c.getContext('2d');
  if (!ctx) return null;
  ctx.putImageData(new ImageData(new Uint8ClampedArray(part.data), part.width, part.height), 0, 0);
  const blob = await new Promise<Blob | null>((ok) => c.toBlob(ok, 'image/png'));
  if (!blob) return null;
  const bytesData = new Uint8Array(await blob.arrayBuffer());
  const { take: id } = await sink.start('png', label);
  const CHUNK = 4 << 20;
  for (let at = 0; at < bytesData.length; at += CHUNK) {
    await sink.piece(id, at, bytesData.subarray(at, at + CHUNK));
  }
  const file = await sink.keep(id);
  takes.registerTake({
    take: id,
    kind: 'screenshot',
    file,
    status: 'unsaved',
    createdAt: Date.now(),
    width: part.width,
    height: part.height,
    bytes: bytesData.length,
    label,
  });
  return { take: id, file };
}

async function finishScrolling() {
  if (!scrollStitch || !scrollPreview.value?.width) return;
  scrollWorking.value = true;
  try {
    const parts: StitchResult[] = [];
    let next = scrollStitch.takeNext();
    while (next) {
      parts.push(next);
      next = scrollStitch.takeNext();
    }
    let firstResult: { take: string; file: OpenedFile } | null = null;
    for (let i = 0; i < parts.length; i++) {
      const label = parts.length > 1 ? `Scrolling screenshot (part ${i + 1} of ${parts.length})` : 'Scrolling screenshot';
      const savedPart = await saveStitchedPart(parts[i]!, label);
      if (i === 0) firstResult = savedPart;
    }
    cancelScrolling();
    if (firstResult) {
      await props.show(firstResult.file, firstResult.take, false);
      emit('inspect');
      if (parts.length > 1) {
        notify('Split into parts', `Created ${parts.length} ordered parts in Recent captures without dropping rows.`);
      }
    }
  } catch (e) {
    report(e);
  } finally {
    scrollWorking.value = false;
  }
}

onBeforeUnmount(() => {
  gone = true;
  releaseScrollStream();
});

defineExpose({
  shoot,
  shooting,
  startScrolling,
  addScrollFrame,
  undoScrollFrame,
  finishScrolling,
  cancelScrolling,
  scrollActive,
  scrollCount,
});
</script>

<template>
  <!-- ── SCREENSHOT STAGE ── -->
  <div class="stack scroll fill" data-testid="screenshot-section">
    <p v-if="!canTakeShot" class="note warn" data-testid="capture-unavailable">{{ can.picture }}</p>
    <p v-if="shotProblem" class="note bad" role="alert" data-testid="shot-problem">{{ shotProblem }}</p>
    <p v-if="countdown" class="countdown num" role="status">Taking screenshot in {{ countdown }} s</p>

    <div v-if="scrollActive" class="stage-card">
      <h3>Guided scrolling capture</h3>
      <p class="muted">{{ scrollNote }}</p>
      <div class="row">
        <button type="button" class="btn" :disabled="scrollWorking || !canTakeShot" @click="addScrollFrame">
          {{ scrollWorking ? 'Capturing…' : scrollCount ? 'Add next scrolled frame' : 'Capture first frame' }}
        </button>
        <button type="button" class="btn" :disabled="!scrollCount || scrollWorking" @click="undoScrollFrame">Undo last</button>
        <button type="button" class="btn" :disabled="!scrollPreview || scrollWorking" @click="finishScrolling">
          Finish &amp; stitch
        </button>
        <button type="button" class="btn quiet" @click="cancelScrolling">Cancel</button>
      </div>
      <p v-if="scrollPreview" class="muted num">
        Stitched size: {{ scrollPreview.width }} × {{ scrollPreview.height }} px · {{ scrollPreview.seams.length }} seam{{
          scrollPreview.seams.length === 1 ? '' : 's'
        }}
        <template v-if="scrollPreview.skippedDuplicates">
          · {{ scrollPreview.skippedDuplicates }} unchanged frame skipped
        </template>
      </p>
      <p v-if="scrollAmbiguous" class="note warn" role="status" data-testid="scroll-ambiguous">
        QuireHut can't tell where this part belongs. Scroll less and add it again.
        <button type="button" class="btn" :disabled="scrollWorking" @click="undoScrollFrame">Undo</button>
      </p>
    </div>

    <div v-else class="stage-card empty-stage">
      <h3>
        {{
          shotSource === 'area'
            ? 'Capture a custom area'
            : shotSource === 'window'
              ? 'Capture a single window'
              : 'Capture a full display'
        }}
      </h3>
      <p class="muted">
        <template v-if="nativeCaps?.nativeScreenshot">
          QuireHut hides briefly while you pick on your live desktop, then opens the result in Inspect &amp; annotate. Press
          Escape to cancel.
        </template>
        <template v-else>
          Choose a window or screen in the system picker. To keep only a custom part, use Area in Inspect &amp; annotate right
          after.
        </template>
      </p>
      <div class="row">
        <button type="button" class="btn" data-testid="take-picture" :disabled="!canTakeShot || shooting" @click="shoot">
          {{ shooting ? 'Capturing…' : 'Take a screen picture' }}
        </button>
        <button v-if="shooting && countdown" type="button" class="btn" @click="abandon = true">Cancel</button>
        <button type="button" class="btn" :disabled="!canTakeShot" @click="startScrolling">Guided scrolling capture…</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.stage-card {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
  max-width: 100%;
  padding: 20px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
  overflow-wrap: anywhere;
}
.stage-card .row {
  flex-wrap: wrap;
}
.empty-stage {
  max-width: 560px;
}
.stack > * {
  min-width: 0;
}
.stage-card h3 {
  margin: 0;
  font-size: 16px;
}
.fill,
.board {
  flex: 1;
  min-height: 0;
}
.countdown {
  font-size: 20px;
  font-weight: 600;
  color: var(--action);
  margin: 0;
}
</style>
