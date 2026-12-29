<script setup lang="ts">
import { computed } from 'vue';
import type { Book, Paper } from './review';
/** A small picture of the pages with the settings as they are typed. */
const props = defineProps<{ paper: Paper; book: Book; watermark?: string }>();
const BOX = 200;
const lines = 26;
const pages = computed(() => {
  const p = props.paper,
    room = props.book.mirrored ? 2 : 1;
  const scale = Math.min(BOX / p.height, (BOX * 1.2) / (p.width * room + (room - 1) * 600));
  const at = (n: number) => Math.round(n * scale * 10) / 10;
  return Array.from({ length: room }, (_, n) => {
    // With mirrored margins the first picture is a left page, so its binding is on the right.
    const swap = room > 1 && n === 0;
    const left = swap ? p.right : p.left + p.binding,
      right = swap ? p.left + p.binding : p.right;
    const top = Math.abs(p.top),
      height = Math.max(0, p.height - top - Math.abs(p.bottom)),
      width = Math.max(0, p.width - left - right);
    const columns = Math.max(1, Math.min(6, p.columns || 1)),
      gap = columns > 1 ? p.gap : 0,
      one = Math.max(0, (width - gap * (columns - 1)) / columns);
    const step = p.height / lines / 1.6;
    const text = [];
    const some = columns > 1 ? Infinity : p.vertical === 'center' || p.vertical === 'bottom' ? 8 : Infinity;
    const count = Math.min(some, Math.floor(height / step));
    const down = p.vertical === 'center' ? (height - count * step) / 2 : p.vertical === 'bottom' ? height - count * step : 0;
    for (let c = 0; c < columns; c++)
      for (let i = 0; i < count; i++)
        text.push({
          x: at(left + c * (one + gap)),
          y: at(top + down + (i + 0.5) * step),
          width: at(one * (i % 7 === 6 ? 0.55 : 1)),
        });
    return {
      x: at(n * (p.width + 600)),
      width: at(p.width),
      height: at(p.height),
      area: { x: at(left), y: at(top), width: at(width), height: at(height) },
      binding: p.binding ? { x: swap ? at(p.width - p.binding) : 0, width: at(p.binding) } : undefined,
      head: at(p.head),
      foot: at(p.height - p.foot),
      text,
      splits:
        p.divided && columns > 1 ? Array.from({ length: columns - 1 }, (_, i) => at(left + (i + 1) * one + (i + 0.5) * gap)) : [],
      frame: at(480),
    };
  });
});
const size = computed(() => {
  const last = pages.value.at(-1)!;
  return { width: Math.max(1, last.x + last.width), height: Math.max(1, last.height) };
});
const colour = computed(() => (/^[0-9a-f]{6}$/i.test(props.book.color ?? '') ? '#' + props.book.color : '#ffffff'));
const edge = computed(() =>
  /^[0-9a-f]{6}$/i.test(props.paper.border?.color ?? '') ? '#' + props.paper.border!.color : '#1a1d24',
);
</script>
<template>
  <svg role="img" aria-label="Picture of the page" :viewBox="`-2 -2 ${size.width + 4} ${size.height + 4}`">
    <g v-for="(p, i) in pages" :key="i" :transform="`translate(${p.x} 0)`">
      <rect :width="p.width" :height="p.height" :fill="colour" stroke="#8a97a5" stroke-width="0.8" />
      <rect v-if="p.binding" :x="p.binding.x" :width="p.binding.width" :height="p.height" fill="#8a97a5" opacity="0.3" />
      <text
        v-if="watermark"
        :x="p.width / 2"
        :y="p.height / 2"
        :transform="`rotate(-45 ${p.width / 2} ${p.height / 2})`"
        text-anchor="middle"
        dominant-baseline="middle"
        :textLength="Math.min(p.width, p.height) * 0.85"
        lengthAdjust="spacingAndGlyphs"
        :font-size="Math.min(34, (Math.min(p.width, p.height) * 1.4) / Math.max(4, watermark.length))"
        fill="#9aa5b1"
        opacity="0.55"
      >
        {{ watermark }}
      </text>
      <line v-for="(t, j) in p.text" :key="j" :x1="t.x" :x2="t.x + t.width" :y1="t.y" :y2="t.y" class="words" />
      <line v-for="x in p.splits" :key="x" :x1="x" :x2="x" :y1="p.area.y" :y2="p.area.y + p.area.height" class="split" />
      <line :x1="p.area.x" :x2="p.area.x + p.area.width * 0.4" :y1="p.head" :y2="p.head" class="edge" />
      <line :x1="p.area.x" :x2="p.area.x + p.area.width * 0.4" :y1="p.foot" :y2="p.foot" class="edge" />
      <rect v-bind="p.area" class="area" />
      <rect
        v-if="paper.border"
        :x="p.frame"
        :y="p.frame"
        :width="Math.max(0, p.width - p.frame * 2)"
        :height="Math.max(0, p.height - p.frame * 2)"
        fill="none"
        :stroke="edge"
        :stroke-width="Math.min(2.5, Math.max(0.6, paper.border.width / 12))"
        :stroke-dasharray="{ dashed: '4 2', dotted: '1 1.5' }[paper.border.style]"
      />
    </g>
  </svg>
</template>
<style scoped>
.words {
  stroke: #b6c0ca;
  stroke-width: 1.4;
}
.split {
  stroke: #5c6675;
  stroke-width: 0.7;
}
.edge {
  stroke: #0563c1;
  stroke-width: 1.4;
  opacity: 0.6;
}
.area {
  fill: none;
  stroke: #0563c1;
  stroke-width: 0.7;
  stroke-dasharray: 2 2;
}
</style>
