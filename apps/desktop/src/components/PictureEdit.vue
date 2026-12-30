<script setup lang="ts">
import { computed, nextTick, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { Area } from '@/bindings/Area';
import { bytes, change } from '@/lib/format';
import { pictureCopy, PictureEditError, type PictureCopy, type PictureInput } from '@/lib/pictureEdit';
import AreaBox from './AreaBox.vue';
import ModalDialog from './ModalDialog.vue';

const props = defineProps<{
  load: (canvas: HTMLCanvasElement) => Promise<PictureInput>;
  apply: (copy: PictureCopy) => void | Promise<void>;
}>();
const emit = defineEmits<{ close: [] }>();
const canvas = useTemplateRef<HTMLCanvasElement>('canvas'),
  approve = useTemplateRef<HTMLButtonElement>('approve'),
  input = shallowRef<PictureInput>(),
  copy = shallowRef<PictureCopy>(),
  whole = shallowRef<Area>({ x: 0, y: 0, w: 0, h: 0 }),
  area = shallowRef(whole.value),
  percent = ref(100),
  format = ref('PNG'),
  quality = ref(85),
  failure = ref(''),
  working = ref(false),
  saving = ref(false);
const zoom = computed(() => Math.min(350 / whole.value.w, 220 / whole.value.h));
onMounted(async () => {
  const c = canvas.value!;
  try {
    const source = await props.load(c);
    whole.value = area.value = { x: 0, y: 0, w: c.width, h: c.height };
    format.value = source.jpeg && source.opaque ? 'JPEG' : 'PNG';
    input.value = source;
  } catch (e) {
    failure.value = e instanceof PictureEditError ? e.message : 'Couldn’t open the picture. Check that it is still available.';
  }
});
function crop(a: Area) {
  const x = Math.round(a.x),
    y = Math.round(a.y);
  area.value = { x, y, w: Math.round(a.x + a.w) - x, h: Math.round(a.y + a.h) - y };
}
const settings = computed(() => ({
  crop: area.value,
  size: percent.value,
  jpeg: format.value === 'JPEG' ? quality.value : undefined,
}));
watch(settings, () => {
  copy.value = undefined;
  failure.value = '';
});
async function preview(event: MouseEvent) {
  if (!canvas.value || !input.value || working.value || saving.value || copy.value) return;
  const button = event.currentTarget;
  const request = settings.value;
  working.value = true;
  failure.value = '';
  try {
    const result = await pictureCopy(canvas.value, input.value, request.crop, request.size, request.jpeg);
    if (request !== settings.value) return;
    copy.value = result;
    await nextTick();
    if (document.activeElement === button) approve.value?.focus();
  } catch (e) {
    if (request === settings.value)
      failure.value = e instanceof PictureEditError ? e.message : 'Couldn’t make the preview. Try a smaller size.';
  } finally {
    working.value = false;
  }
}
async function use() {
  if (!copy.value || saving.value) return;
  saving.value = true;
  try {
    await props.apply(copy.value);
    emit('close');
  } catch {
    failure.value = 'Couldn’t use the copy. Close this window and check the picture.';
  } finally {
    saving.value = false;
  }
}
</script>
<template>
  <ModalDialog class="edit" title="Crop and compress" @close="!saving && emit('close')">
    <div class="pair" v-show="input" :inert="saving">
      <div class="view">
        <div class="sheet" :style="input ? { width: `${whole.w * zoom}px`, height: `${whole.h * zoom}px` } : {}">
          <canvas ref="canvas" role="img" aria-label="Original picture" />
          <AreaBox
            v-if="input"
            :area="area"
            :zoom="zoom"
            :max-w="whole.w"
            :max-h="whole.h"
            :min="1"
            label="Part to keep"
            shade
            @change="crop"
          />
        </div>
      </div>
      <div class="view">
        <img v-if="copy" :src="copy.data" alt="Preview of the copy" />
        <span v-else class="muted">{{ working ? 'Making the preview…' : 'Preview the copy before using it.' }}</span>
      </div>
      <template v-if="input">
        <p>Original · {{ input.width }} × {{ input.height }} · {{ bytes(input.bytes) }}</p>
        <p role="status">
          <template v-if="copy"
            >{{ format }} preview · {{ copy.width }} × {{ copy.height }} · {{ bytes(copy.bytes) }} ({{
              change(input.bytes, copy.bytes)
            }})</template
          >
        </p>
      </template>
    </div>
    <template v-if="input">
      <div class="row options" :inert="saving">
        <button type="button" class="btn" @click="area = whole">Reset crop</button>
        <label
          >Copy size <input v-model.number="percent" type="range" min="5" max="100" step="5" :aria-valuetext="percent + '%'" />{{
            percent
          }}%</label
        >
        <label v-if="input.opaque"
          >Format
          <select v-model="format" class="input">
            <option>PNG</option>
            <option>JPEG</option>
          </select></label
        >
        <label v-if="format === 'JPEG'"
          >Quality <input v-model.number="quality" type="range" min="10" max="100" />{{ quality }}</label
        >
      </div>
      <p class="hint">
        <span aria-live="polite">Crop: {{ area.w }} × {{ area.h }} pixels at {{ area.x }}, {{ area.y }}.</span>
        Drag the frame or use arrow keys on its edges. Hold Shift for 10 pixels.
      </p>
      <p class="hint">
        The original stays unchanged. The copy leaves out camera details.
        <template v-if="input.width !== whole.w || input.height !== whole.h"
          >Editing a reduced copy ({{ whole.w }} × {{ whole.h }}).</template
        >
        <template v-if="format === 'JPEG'">JPEG can lose detail.</template>
        <template v-else>Reduce the size to compress the PNG.</template>
        <template v-if="input.wordWidth">The size in the Word file may differ.</template>
        <template v-if="copy && copy.wordWidth !== input.wordWidth"
          >Width on the page reduced to {{ copy.wordWidth }} pixels to fit.</template
        >
        {{ input.warning }}
      </p>
    </template>
    <p v-else-if="!failure" role="status">Opening the picture…</p>
    <p v-if="failure" role="alert">{{ failure }}</p>
    <div class="actions">
      <button type="button" class="btn" :disabled="saving" @click="emit('close')">Cancel</button>
      <button type="button" class="btn" :disabled="!input || saving" :aria-disabled="working || !!copy" @click="preview">
        Preview copy
      </button>
      <button ref="approve" type="button" class="btn primary" :disabled="!copy" :aria-disabled="saving || !copy" @click="use">
        {{ saving ? 'Saving…' : 'Use copy' }}
      </button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.edit :deep(.dialog) {
  width: min(820px, 100%);
}
.pair {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px 16px;
  text-align: center;
}
.view {
  display: grid;
  place-items: center;
  height: 244px;
  border: 1px solid var(--line);
  border-radius: var(--r);
}
.sheet {
  position: relative;
  overflow: clip;
  overflow-clip-margin: 11px;
}
canvas {
  display: block;
  width: 100%;
  height: 100%;
}
img {
  max-width: 350px;
  max-height: 220px;
}
.options,
label {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.options {
  gap: 16px;
}
label input {
  width: 110px;
}
select.input {
  width: auto;
}
p {
  margin: 0;
}
</style>
