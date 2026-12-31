<script setup lang="ts">
import { computed, ref, shallowRef, useTemplateRef } from 'vue';
import PictureEdit from '@/components/PictureEdit.vue';
import { pictureSide, wordBytes, wordPixels, type PictureCopy } from '@/lib/pictureEdit';
import type { Picture } from './layout';
const props = defineProps<{ picture: Picture; disabled: boolean }>();
const emit = defineEmits<{
  change: [picture: Picture, typed?: { place: string; before: string; after: string }];
  caption: [];
}>();
const least = 48,
  // A picture of the file can be wider than a new one.
  most = Math.max(600, props.picture.width);
const wraps = [
  ['', 'In line with the text'],
  ['square', 'Words on both sides'],
  ['topBottom', 'Words above and below'],
  ['behind', 'Behind the words'],
  ['front', 'In front of the words'],
] as const;
const sides = [
  ['left', 'Left'],
  ['center', 'Centre'],
  ['right', 'Right'],
] as const;
/** Settings that this has no name for stay in the file until another one is chosen. */
const kept = (value?: string) => value === 'kept';
function put(key: 'wrap' | 'align' | 'vertical', event: Event) {
  const value = (event.target as HTMLSelectElement).value,
    next: Picture = { ...props.picture };
  if (value) next[key] = value;
  else delete next[key];
  // Only a picture beside the words has a height on the page.
  if (!next.wrap) {
    delete next.vertical;
    if (kept(next.align)) delete next.align;
  }
  emit('change', next);
}
const shift = computed(() => ({
  marginInline: props.picture.align === 'center' ? 'auto' : props.picture.align === 'right' ? 'auto 0' : undefined,
}));
const pulled = ref<number>();
const image = useTemplateRef<HTMLImageElement>('image'),
  editing = shallowRef<Picture>();

/** New Word pictures are already upright, still PNG copies prepared by the worker. */
async function load(canvas: HTMLCanvasElement) {
  const img = image.value,
    picture = editing.value;
  if (!img || !picture || picture.data.length > Math.ceil(wordBytes / 3) * 4) throw new Error();
  const bytes = atob(picture.data).length;
  if (bytes > wordBytes) throw new Error();
  await img.decode();
  const { naturalWidth: width, naturalHeight: height } = img;
  if (!width || !height || Math.max(width, height) > pictureSide || width * height > wordPixels) throw new Error();
  canvas.width = width;
  canvas.height = height;
  const at = canvas.getContext('2d');
  if (!at) throw new Error();
  at.drawImage(img, 0, 0);
  return { width, height, bytes, wordWidth: picture.width };
}
function apply(copy: PictureCopy) {
  if (props.disabled || props.picture !== editing.value || !copy.wordWidth) throw new Error();
  emit('change', { ...props.picture, data: copy.data.slice('data:image/png;base64,'.length), width: copy.wordWidth });
}
let start: { x: number; width: number; scale: number } | undefined;
function grab(e: PointerEvent) {
  const img = (e.currentTarget as HTMLElement).parentElement!.querySelector('img')!;
  const shown = img.getBoundingClientRect().width;
  start = { x: e.clientX, width: props.picture.width, scale: shown ? img.offsetWidth / shown : 1 };
  (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
}
function pull(e: PointerEvent) {
  if (start) pulled.value = Math.round(Math.max(least, Math.min(most, start.width + (e.clientX - start.x) * start.scale)));
}
/** One change for the whole pull, so one Undo takes it back. */
function drop() {
  const width = pulled.value;
  start = undefined;
  pulled.value = undefined;
  if (width && width !== props.picture.width) emit('change', { ...props.picture, width });
}
function describe(after: string) {
  emit('change', { ...props.picture, description: after }, { place: 'description', before: props.picture.description, after });
}
/** The options lie over the words, so they close when the person goes on elsewhere. */
function left(e: FocusEvent) {
  const figure = e.currentTarget as HTMLElement,
    to = e.relatedTarget as HTMLElement | null;
  // A dialog gives the keyboard back to the button that opened it.
  if (to && !figure.contains(to) && !to.closest('[role=dialog]')) figure.querySelector('details')!.open = false;
}
function cancel() {
  start = undefined;
  pulled.value = undefined;
}
</script>
<template>
  <figure tabindex="0" @focusout="left">
    <span class="frame" :style="shift">
      <img
        ref="image"
        :alt="picture.description"
        :src="'data:image/png;base64,' + picture.data"
        :width="pulled ?? picture.width"
        draggable="false"
      />
      <span
        v-if="!disabled"
        class="grip"
        title="Drag to resize"
        @pointerdown.prevent="grab"
        @pointermove="pull"
        @pointerup="drop"
        @pointercancel="cancel"
      ></span>
    </span>
    <details>
      <summary>Picture options</summary>
      <label
        >Width in pixels<input
          type="range"
          min="48"
          :max="most"
          step="8"
          :disabled="disabled"
          :value="picture.width"
          @change="emit('change', { ...picture, width: Number(($event.target as HTMLInputElement).value) })"
        />{{ picture.width }}</label
      >
      <label
        >Description<input
          class="input"
          type="text"
          maxlength="240"
          :disabled="disabled"
          :value="picture.description"
          @input="describe(($event.target as HTMLInputElement).value)"
      /></label>
      <label
        >Words around it<select
          class="select"
          aria-label="Words around the picture"
          :disabled="disabled"
          :value="picture.wrap ?? ''"
          @change="put('wrap', $event)"
        >
          <option v-for="[id, name] of wraps" :key="id" :value="id">{{ name }}</option>
          <option v-if="kept(picture.wrap)" value="kept">As in the file</option>
        </select></label
      >
      <label
        >Side<select
          class="select"
          aria-label="Side of the picture"
          :disabled="disabled"
          :value="picture.align ?? 'left'"
          @change="put('align', $event)"
        >
          <option v-for="[id, name] of sides" :key="id" :value="id">{{ name }}</option>
          <option v-if="kept(picture.align)" value="kept">As in the file</option>
        </select></label
      >
      <label v-if="picture.wrap"
        >Height on the page<select
          class="select"
          aria-label="Height on the page"
          :disabled="disabled"
          :value="picture.vertical ?? ''"
          @change="put('vertical', $event)"
        >
          <option value="">Beside its paragraph</option>
          <option value="top">Top of the text</option>
          <option value="bottom">Bottom of the text</option>
          <option v-if="kept(picture.vertical)" value="kept">As in the file</option>
        </select></label
      >
      <p v-if="picture.wrap">The words go around it in the Word and PDF copy. Open PDF preview to see it.</p>
      <button type="button" class="btn" :disabled="disabled" @click="emit('caption')">Add caption</button>
      <button v-if="!picture.original" type="button" class="btn" :disabled="disabled" @click="editing = picture">
        Crop and compress
      </button>
      <p v-else>This picture is from the file and keeps its full quality. A smaller copy is shown here.</p>
    </details>
    <Teleport to="body">
      <PictureEdit v-if="editing" :load="load" :apply="apply" @close="editing = undefined" />
    </Teleport>
  </figure>
</template>
<style scoped>
figure {
  position: relative;
  margin: 0;
}
img {
  display: block;
  max-width: 100%;
  height: auto;
}
.frame {
  position: relative;
  display: block;
  width: fit-content;
  max-width: 100%;
}
.grip {
  position: absolute;
  right: -6px;
  bottom: -2px;
  width: 14px;
  height: 14px;
  background: #0563c1;
  border: 2px solid #ffffff;
  border-radius: 50%;
  cursor: nwse-resize;
  opacity: 0;
  touch-action: none;
}
/* Below the picture and over the words that follow, so that the picture keeps its height on the page. */
details {
  position: absolute;
  z-index: 3;
  top: 100%;
  inset-inline-start: 0;
  visibility: hidden;
  padding: 4px 8px;
  font: 12px var(--font);
  /* The paper is always light, but these are tools of the window. */
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 8px;
  box-shadow: 0 4px 16px rgb(21 40 33 / 14%);
}
figure:focus-within details,
details[open] {
  visibility: visible;
}
figure:hover .grip,
figure:focus-within .grip {
  opacity: 1;
}
details p {
  max-width: 300px;
  margin: 8px 0;
}
summary {
  cursor: pointer;
  color: var(--blue);
}
label {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-block: 8px;
  flex-wrap: wrap;
}
</style>
