<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import PictureEdit from '@/components/PictureEdit.vue';
import type { MdChange } from '@/bindings/MdChange';
import { put, type Span } from '@/lib/markdown/text';
import { modals } from '@/lib/shortcuts';
import type { Linked } from '@/lib/markdown/links';
import type { PictureCopy } from '@/lib/pictureEdit';
import { forEditing, local, store } from '../pictures';
import { leafAt } from './edits';
import type FinishedText from './FinishedText.vue';
import { beside, described, pictureAt, resized, widthOf } from './pictures';
import { useReach } from './reach';
import { wordsOf } from './seen';

/** What can be done with the picture at the cursor: its size, its words, a close look, and the text in it. */
const props = defineProps<{ field: InstanceType<typeof FinishedText>; selection: Span; off: boolean; locked: boolean }>();
const bar = useTemplateRef<HTMLElement>('bar'),
  first = useTemplateRef<HTMLInputElement>('first');
const {
  inside,
  keys,
  enter,
  on: reach,
} = useReach(
  () => bar.value,
  () => props.field.focus(),
);
const start = computed(() => {
  const { start, end } = props.selection;
  const leaf = leafAt(props.field.text(), start);
  if (end !== start && (leaf?.start !== start || leaf.end !== end)) return -1;
  return leaf?.kind === 'picture' ? leaf.start + (leaf.marks.length ? 1 : 0) : -1;
});
const mode = ref<'size' | 'words' | 'text' | 'busy'>('size'),
  gone = ref(false),
  held = ref(false),
  failure = ref(''),
  found = ref(''),
  words = ref(''),
  caption = ref(''),
  width = ref(100),
  full = ref(''),
  spot = shallowRef({ left: '0px', top: '0px' }),
  corner = shallowRef<{ left: string; top: string }>();
const picture = computed(() => (start.value < 0 ? null : pictureAt(props.field.text().l, start.value)));
const editing = shallowRef<Linked>();
const on = computed(
  () =>
    !!picture.value &&
    !editing.value &&
    // A question of the notes stands in front. The full size is a window of these tools, which get the keyboard back.
    (!modals.open || !!full.value) &&
    !props.off &&
    !gone.value &&
    !!props.field.spot &&
    (props.field.here || inside.value || mode.value !== 'size' || !!failure.value || held.value),
);
const join = computed(() => (picture.value ? beside(props.field.text(), start.value) : null));
let turn = 0;
watch([start, () => picture.value?.address], () => {
  turn++;
  mode.value = 'size';
  gone.value = false;
  failure.value = '';
  found.value = '';
});
watch(picture, (x) => (width.value = (x && widthOf(x)) || 100), { immediate: true });

const box = () => props.field.pictureBox(start.value);
async function place() {
  if (!on.value) return;
  await nextTick();
  const el = bar.value,
    b = box()?.getBoundingClientRect();
  if (!el || !b) return;
  // Below the picture, or over its lower edge when there is no room for it.
  const below = b.bottom + 8,
    room = window.innerHeight - el.offsetHeight - 8;
  spot.value = {
    left: Math.max(8, Math.min(b.left, window.innerWidth - el.offsetWidth - 8)) + 'px',
    top: Math.max(8, Math.min(below, room)) + 'px',
  };
  // The corner to pull is the one of the picture itself. A caption lies below it.
  const at = box()?.querySelector('img')?.getBoundingClientRect() ?? b,
    view = props.field.scroller()?.getBoundingClientRect(),
    seen = !view || (at.bottom > view.top && at.bottom < view.bottom);
  corner.value = seen ? { left: at.right - 9 + 'px', top: at.bottom - 9 + 'px' } : undefined;
}
watch(on, (now) => now || (inside.value = false));
watch([on, () => props.field.spot, mode, width, failure], place, { flush: 'post', immediate: true });
function make(c: MdChange | null, stay = false) {
  if (!c || props.locked) return;
  props.field.make(c);
  if (!stay) props.field.focus();
}
function size(percent: number) {
  width.value = Math.max(5, Math.min(100, Math.round(percent)));
  const el = box();
  if (el) el.style.width = width.value + '%';
}
function sized() {
  // Each arrow key is a change of its own, so the slider keeps the keyboard.
  if (picture.value && (widthOf(picture.value) || 100) !== width.value) make(resized(picture.value, width.value), keys.value);
}
let from = 0,
  wide = 0,
  line = 1;
function grab(e: PointerEvent) {
  const b = box();
  if (e.button || !b || props.locked) return;
  e.preventDefault();
  held.value = true;
  (e.target as HTMLElement).setPointerCapture(e.pointerId);
  from = e.clientX;
  wide = b.getBoundingClientRect().width;
  line = b.closest('.ln')?.clientWidth || wide || 1;
}
function drag(e: PointerEvent) {
  if (held.value) size(((wide + e.clientX - from) / line) * 100);
}
function drop() {
  if (!held.value) return;
  held.value = false;
  sized();
}
function write() {
  words.value = picture.value?.words ?? '';
  caption.value = picture.value?.title ?? '';
  mode.value = 'words';
  void nextTick(() => first.value?.focus());
}
function written() {
  const x = picture.value;
  mode.value = 'size';
  if (x) make(described(x, words.value, caption.value));
}
/** Whether the full size was asked for in the tools and not with the mouse in the note. */
let asked = false;
function look() {
  asked = !!bar.value?.contains(document.activeElement);
  full.value = box()?.querySelector('img')?.src ?? '';
}
async function unlook() {
  full.value = '';
  await nextTick();
  if (asked) void enter('Show it in full size');
  else props.field.focus();
}
function edit() {
  asked = !!bar.value?.contains(document.activeElement);
  editing.value = picture.value ?? undefined;
}
async function useCopy(copy: PictureCopy) {
  const x = editing.value;
  if (!x || props.locked || x !== picture.value) throw new Error();
  // Change only this destination, not its caption, spacing, attributes or other uses of the same asset.
  const from = x.range.start + x.words.length + 4;
  const offset = props.field.text().l.slice(from, x.range.end).indexOf(x.address);
  if (offset < 0) throw new Error();
  const address = await store(copy.data);
  if (props.locked || x !== picture.value || x !== editing.value || address === x.address) throw new Error();
  editing.value = undefined;
  make(put(from + offset, from + offset + x.address.length, address, x.range.start));
}
function endEdit() {
  if (!editing.value) return;
  editing.value = undefined;
  if (asked) void enter('Crop and compress');
  else props.field.focus();
}
/** Text recognition works on this computer, with the languages from Settings. */
async function read() {
  const reference = picture.value?.address;
  if (!reference || mode.value === 'busy') return;
  const mine = ++turn;
  mode.value = 'busy';
  failure.value = '';
  try {
    const text = await wordsOf(reference);
    if (mine !== turn) return;
    found.value = text;
    mode.value = text ? 'text' : 'size';
    // The button that asked for it is gone.
    if (text && inside.value) void enter();
    if (!text) failure.value = 'No text was found in this picture.';
  } catch {
    if (mine !== turn) return;
    mode.value = 'size';
    failure.value = 'Couldn’t read this picture. Check Text recognition in Settings.';
  }
}
async function copy() {
  try {
    await navigator.clipboard.writeText(found.value);
    mode.value = 'size';
    props.field.focus();
  } catch {
    failure.value = 'Couldn’t copy. Put the text below instead.';
  }
}
function below() {
  const t = props.field.text(),
    line = t.l.line(start.value),
    end = t.l.start(line) + t.l.text[line]!.length,
    // What was in a picture is only words here. No sign of it may start a list, a link or a heading.
    text = found.value.replace(/[\\`*_{}[\]<>#|~$!+=-]/g, '\\$&').replace(/^(\s*\d+)([.)])/gm, '$1\\$2');
  mode.value = 'size';
  const words = props.field.ends('\n\n' + text);
  make({
    edits: [{ range: { start: end, end }, text: words }],
    selection: { start: end + words.length, end: end + words.length },
  });
}
function remove() {
  const x = picture.value;
  if (x) make({ edits: [{ range: x.range, text: '' }], selection: { start: x.range.start, end: x.range.start } });
}
function cancel() {
  mode.value = 'size';
  gone.value = true;
  props.field.focus();
}
const again = () => void place();
onMounted(() => {
  window.addEventListener('resize', again);
  document.addEventListener('scroll', again, true);
});
onBeforeUnmount(() => {
  turn++;
  editing.value = undefined;
  window.removeEventListener('resize', again);
  document.removeEventListener('scroll', again, true);
});
defineExpose({
  look,
  /** Whether the cursor is at a picture. */
  there: computed(() => !!picture.value),
  /** Takes the keyboard to the tools. False when the cursor is not at a picture. */
  enter: () => {
    if (!picture.value || props.off) return false;
    gone.value = false;
    void enter();
    return true;
  },
  close: () => {
    if (!on.value) return false;
    gone.value = true;
    return true;
  },
});
</script>
<template>
  <Teleport to="body">
    <div
      v-if="on"
      ref="bar"
      class="picture-tools"
      role="group"
      aria-label="Picture"
      :style="spot"
      @mousedown="(e) => (e.target as HTMLElement).tagName !== 'INPUT' && e.preventDefault()"
      v-on="reach"
      @keydown.f6.stop.prevent="field.focus()"
      @keydown.esc.stop.prevent="cancel"
    >
      <form v-if="mode === 'words'" class="row" @submit.prevent="written">
        <label><span>Caption</span><input ref="first" v-model="caption" class="input" maxlength="1000" /></label>
        <label><span>For people who can’t see it</span><input v-model="words" class="input" maxlength="1000" /></label>
        <button type="submit" class="btn quiet text">Apply</button>
      </form>
      <template v-else-if="mode === 'text'">
        <button type="button" class="btn quiet text" @click="copy"><AppIcon name="copy" :size="16" />Copy the text</button>
        <button type="button" class="btn quiet text" :disabled="locked" @click="below">
          <AppIcon name="text" :size="16" />Put the text below
        </button>
      </template>
      <template v-else>
        <label class="size" title="Width"
          ><AppIcon name="image" :size="16" /><input
            type="range"
            min="10"
            max="100"
            step="5"
            aria-label="Picture width"
            :disabled="locked"
            :value="width"
            :aria-valuetext="width + ' percent of the line'"
            @input="size(+($event.target as HTMLInputElement).value)"
            @change="sized"
          /><output>{{ width }}%</output></label
        >
        <button
          v-if="join"
          type="button"
          class="btn quiet"
          title="Beside the picture above"
          aria-label="Put it beside the picture above"
          :disabled="locked"
          @click="make(join)"
        >
          <AppIcon name="split" :size="18" />
        </button>
        <button type="button" class="btn quiet" title="Caption" aria-label="Caption" :disabled="locked" @click="write">
          <AppIcon name="edit-text" :size="18" />
        </button>
        <button
          v-if="picture && local.test(picture.address)"
          type="button"
          class="btn quiet"
          title="Crop and compress"
          aria-label="Crop and compress"
          :disabled="locked || mode === 'busy'"
          @click="edit"
        >
          <AppIcon name="crop" :size="18" />
        </button>
        <button type="button" class="btn quiet" title="Full size" aria-label="Show it in full size" @click="look">
          <AppIcon name="resize" :size="18" />
        </button>
        <button
          type="button"
          class="btn quiet"
          title="Text in this picture"
          aria-label="Read the text in this picture"
          :aria-disabled="mode === 'busy' || undefined"
          @click="read"
        >
          <AppIcon name="scan-text" :size="18" />
        </button>
        <button type="button" class="btn quiet" title="Remove" aria-label="Remove the picture" :disabled="locked" @click="remove">
          <AppIcon name="trash" :size="18" />
        </button>
        <span v-if="mode === 'busy'" class="said" role="status">Reading…</span>
      </template>
      <span v-if="failure" class="said" role="alert">{{ failure }}</span>
    </div>
    <span
      v-if="on && corner && !locked"
      class="picture-corner"
      :style="corner"
      aria-hidden="true"
      @pointerdown="grab"
      @pointermove="drag"
      @pointerup="drop"
      @pointercancel="drop"
    />
    <PictureEdit v-if="editing" :load="(canvas) => forEditing(editing!.address, canvas)" :apply="useCopy" @close="endEdit" />
    <ModalDialog v-if="full" :title="picture?.title || picture?.words || 'Picture'" wide @close="unlook">
      <div class="picture-full"><img :src="full" :alt="picture?.words ?? ''" /></div>
      <div class="row picture-done"><button type="button" class="btn primary" @click="unlook">Close</button></div>
    </ModalDialog>
  </Teleport>
</template>
<style scoped>
.picture-tools {
  position: fixed;
  z-index: 60;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  max-width: calc(100vw - 16px);
  padding: 4px;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--panel);
  color: var(--ink);
  box-shadow: var(--shadow-3);
  font-size: 13px;
}
.btn {
  min-width: 32px;
  height: 32px;
  padding: 0;
  justify-content: center;
}
.btn.text {
  padding: 0 12px;
}
.size {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 8px;
  color: var(--muted);
}
.size input {
  width: 110px;
  accent-color: var(--action);
}
.size output {
  width: 4ch;
  text-align: right;
  font-variant-numeric: tabular-nums;
}
form {
  flex-wrap: wrap;
  align-items: flex-end;
  gap: 8px;
  padding: 4px;
}
form label {
  display: grid;
  gap: 4px;
  color: var(--muted);
}
form .input {
  width: 200px;
}
.said {
  padding: 0 8px;
}
.picture-corner {
  position: fixed;
  z-index: 59;
  width: 18px;
  height: 18px;
  border: 3px solid var(--panel);
  border-radius: 50%;
  background: var(--action);
  box-shadow: var(--shadow-1);
  cursor: nwse-resize;
  touch-action: none;
}
.picture-full {
  display: grid;
  place-items: center;
  min-height: 0;
  overflow: auto;
}
.picture-done {
  justify-content: flex-end;
}
.picture-full img {
  max-width: 100%;
}
</style>
