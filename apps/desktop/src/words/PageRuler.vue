<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue';
import { settings } from '@/lib/store';
import { moved, placeOf, said, snap, stepOf, ticks, type Indents, type Mark } from './ruler';
import type { Paper } from './review';

/** Margins of the pages and indents of the paragraph, where they can be seen and moved. */
const props = defineProps<{
  paper: Paper;
  zoom: number;
  /** Of the paragraph at the cursor. A table, a picture or a list has none here. */
  indents: Indents | undefined;
  /** Lines of this paragraph begin at the right. */
  rtl: boolean;
  /** The margins belong to the pages, which a protected document keeps. */
  margins: boolean;
  disabled: boolean;
}>();
const emit = defineEmits<{ margin: [side: 'left' | 'right', twips: number]; indent: [change: Partial<Indents>] }>();
const names: Record<Mark, string> = {
  leftMargin: 'Left margin',
  rightMargin: 'Right margin',
  first: 'First line',
  indent: 'Left indent',
  right: 'Right indent',
};
const none: Indents = { indent: 0, right: 0, first: 0 };
const unit = computed(() => settings.units);
/** What a mark that is being moved says. Nothing in the document changes before it is let go. */
const held = ref<{ mark: Mark; value: number }>();
const focused = ref<Mark>();
const hint = computed(() => held.value?.mark ?? focused.value);
const paper = computed((): Paper => {
  const h = held.value;
  if (h?.mark === 'leftMargin') return { ...props.paper, left: h.value };
  return h?.mark === 'rightMargin' ? { ...props.paper, right: h.value } : props.paper;
});
const indents = computed((): Indents => {
  const now = props.indents ?? none,
    h = held.value;
  return h && h.mark in now ? { ...now, [h.mark]: h.value } : now;
});
const dots = (n: number) => (n / 15) * (props.zoom / 100);
const marks = computed(() => [
  ...(props.margins ? (['leftMargin', 'rightMargin'] as const) : []),
  ...(props.indents ? (['first', 'indent', 'right'] as const) : []),
]);
/** Marks of a paragraph from the right stand the other way round. The margins do not. */
const turned = (mark: Mark) => props.rtl && !mark.endsWith('Margin');
const place = (mark: Mark) => {
  if (!turned(mark)) return dots(placeOf(mark, paper.value, indents.value));
  const p = paper.value,
    text = placeOf(mark, p, indents.value) - p.left - p.binding;
  return dots(p.width - p.right - text);
};
const value = (mark: Mark) =>
  mark === 'leftMargin' ? paper.value.left : mark === 'rightMargin' ? paper.value.right : indents.value[mark];
// The margin handles sit one button width away from the indents. Leave their numbers clear at every zoom.
const scale = computed(() => {
  const width = dots(paper.value.width);
  const handles = props.margins
    ? [
        place('leftMargin') + (dots(paper.value.left) < 40 ? 28 : -28),
        place('rightMargin') + (dots(paper.value.right) < 40 ? -28 : 28),
      ]
    : [];
  let end = 0;
  return ticks(paper.value, unit.value).filter((t) => {
    if (!t.label) return true;
    const x = dots(t.at),
      half = t.label.length * 3 + 2;
    if (x - half < end || x + half > width || handles.some((h) => Math.abs(h - x) < half + 2)) return false;
    end = x + half;
    return true;
  });
});
function to(mark: Mark, at: number) {
  const p = props.paper;
  const place = turned(mark) ? p.left + p.binding + (p.width - p.right - at) : at;
  return moved(mark, place, p, props.indents ?? none);
}
const box = ref<HTMLElement>();
let stop: (() => void) | undefined;
function press(e: PointerEvent, mark: Mark) {
  if (props.disabled || e.button || stop) return;
  const el = e.currentTarget as HTMLElement,
    from = value(mark),
    off = e.clientX - (box.value?.getBoundingClientRect().left ?? 0) - place(mark);
  el.setPointerCapture?.(e.pointerId);
  const move = (m: PointerEvent) => {
    const x = m.clientX - (box.value?.getBoundingClientRect().left ?? 0) - off;
    const next = to(mark, x / dots(1));
    // With Alt a mark can stand anywhere.
    held.value = { mark, value: m.altKey ? Math.round(next) : to(mark, placed(mark, snap(next, unit.value))) };
  };
  const done = (keep: boolean) => () => {
    stop?.();
    const next = held.value;
    held.value = undefined;
    if (keep && next && next.value !== from) set(mark, next.value);
  };
  const up = done(true),
    away = done(false),
    key = (k: KeyboardEvent) => k.key === 'Escape' && (k.preventDefault(), away());
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', away);
  el.addEventListener('lostpointercapture', away);
  window.addEventListener('keydown', key, true);
  stop = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', away);
    el.removeEventListener('lostpointercapture', away);
    window.removeEventListener('keydown', key, true);
    stop = undefined;
  };
}
onBeforeUnmount(() => stop?.());
/** The place on the paper that gives a mark this value. */
function placed(mark: Mark, n: number) {
  const p = props.paper,
    now = { ...(props.indents ?? none) };
  const own =
    mark === 'leftMargin'
      ? placeOf(mark, { ...p, left: n }, now)
      : mark === 'rightMargin'
        ? placeOf(mark, { ...p, right: n }, now)
        : placeOf(mark, p, { ...now, [mark]: n });
  return turned(mark) ? p.width - p.right - (own - p.left - p.binding) : own;
}
function set(mark: Mark, n: number) {
  if (mark === 'leftMargin' || mark === 'rightMargin') emit('margin', mark === 'leftMargin' ? 'left' : 'right', Math.round(n));
  else emit('indent', { [mark]: Math.round(n) });
}
const limit = (mark: Mark, direction: number) => to(mark, placed(mark, direction * Infinity));
function key(e: KeyboardEvent, mark: Mark) {
  const by = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[e.key];
  const end = e.key === 'Home' ? -1 : e.key === 'End' ? 1 : 0;
  if ((!by && !end) || props.disabled || e.ctrlKey || e.metaKey || e.altKey) return;
  e.preventDefault();
  e.stopPropagation();
  const next = by ? to(mark, placed(mark, snap(value(mark) + by * stepOf(unit.value), unit.value))) : limit(mark, end);
  if (Math.round(next) !== value(mark)) set(mark, next);
}
</script>
<template>
  <div ref="box" class="ruler" role="group" aria-label="Ruler" :style="{ width: dots(paper.width) + 'px' }" @mousedown.prevent>
    <div
      class="text"
      :style="{
        left: dots(paper.left + paper.binding) + 'px',
        width: dots(paper.width - paper.left - paper.binding - paper.right) + 'px',
      }"
    />
    <span
      v-for="t of scale"
      :key="t.at"
      :class="['tick', { half: t.half, whole: t.label !== undefined }]"
      :style="{ left: dots(t.at) + 'px' }"
      aria-hidden="true"
      >{{ t.label }}</span
    >
    <button
      v-for="m of marks"
      :key="m"
      type="button"
      :class="['mark', m, { held: held?.mark === m, inside: m.endsWith('Margin') && dots(value(m)) < 40 }]"
      :style="{ left: place(m) + 'px' }"
      role="slider"
      :aria-label="names[m]"
      :aria-valuemin="limit(m, -1)"
      :aria-valuemax="limit(m, 1)"
      :aria-valuenow="value(m)"
      :aria-valuetext="said(value(m), unit)"
      :title="names[m] + ': ' + said(value(m), unit)"
      :disabled="disabled"
      @focus="focused = m"
      @blur="focused = undefined"
      @pointerdown="press($event, m)"
      @keydown="key($event, m)"
    />
    <output v-if="hint" class="said" aria-hidden="true" :style="{ left: `clamp(64px, ${place(hint)}px, 100% - 64px)` }">
      {{ held ? '' : names[hint] + ': ' }}{{ said(value(hint), unit) }}
    </output>
  </div>
</template>
<style scoped>
.ruler {
  position: relative;
  height: 56px;
  background: var(--stage);
  border: 1px solid var(--line);
  border-radius: 3px;
  box-sizing: content-box;
  font: 10px/1 var(--font);
  color: var(--muted);
  user-select: none;
}
.text {
  position: absolute;
  top: 0;
  bottom: 0;
  background: var(--panel);
}
.tick {
  position: absolute;
  top: 26px;
  width: 1px;
  height: 4px;
  background: var(--line);
}
.tick.half {
  top: 25px;
  height: 6px;
  background: var(--muted);
}
.tick.whole {
  top: 23px;
  width: 30px;
  height: 10px;
  transform: translateX(-50%);
  text-align: center;
  background: none;
}
/* The part that can be taken hold of is larger than what is drawn. */
.mark {
  position: absolute;
  width: 28px;
  height: 28px;
  transform: translateX(-50%);
  padding: 0;
  border: 0;
  background: none;
  cursor: ew-resize;
  touch-action: none;
}
.mark::before {
  content: '';
  position: absolute;
  inset: 6px 7px;
  background: var(--ink);
}
@media (forced-colors: active) {
  .mark::before {
    forced-color-adjust: none;
    background: ButtonText !important;
  }
}
.mark:hover::before,
.mark.held::before,
.mark:focus-visible::before {
  background: var(--accent);
}
.mark:disabled {
  cursor: default;
}
.mark:disabled::before {
  background: var(--muted);
}
.first {
  top: 0;
}
.first::before {
  bottom: 10px;
  clip-path: polygon(0 0, 100% 0, 100% 40%, 50% 100%, 0 40%);
}
.indent,
.right {
  bottom: 0;
}
.indent::before,
.right::before {
  top: 10px;
  clip-path: polygon(50% 0, 100% 60%, 100% 100%, 0 100%, 0 60%);
}
/* Beside the text, as the marks of a paragraph usually stand at the same place. */
.leftMargin,
.rightMargin {
  top: 14px;
}
.leftMargin,
.rightMargin.inside {
  transform: translateX(-150%);
}
.rightMargin,
.leftMargin.inside {
  transform: translateX(50%);
}
.leftMargin::before,
.rightMargin::before {
  inset: 2px 12px;
  background: var(--muted);
}
.said {
  position: absolute;
  z-index: 1;
  pointer-events: none;
  top: 60px;
  padding: 4px 8px;
  transform: translateX(-50%);
  white-space: nowrap;
  font-size: 12px;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 4px;
}
</style>
