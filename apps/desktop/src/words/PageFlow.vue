<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, provide, ref, shallowRef, watch, type CSSProperties } from 'vue';
import { useVisible } from '@/lib/shortcuts';
import { linesOf, type Bar } from './measure';
import { paginate, type Item, type Laid } from './paginate';
import { GAP, px, type Page } from './sheets';
import { roomKey, type Room, farKey } from './rooms';
import type { Part } from './edges';
import type { Block, Paper } from './review';

/** Text on pages, with a gap between them. The words stand in one long column. At the end of every page something without a
 * look stands in their way, so that a line that does not fit begins on the next page, while typing too. */
const props = defineProps<{
  /** The blocks of the slot, in the same order. */
  blocks: readonly Block[];
  /** What is known of a block without measuring it. */
  about: (i: number) => Omit<Item, 'lines'>;
  paper: Paper;
  mirrored: boolean;
  /** Without this, everything is one long sheet. */
  on: boolean;
  pages: readonly Page[];
  room: (page: Page) => { top: number; bottom: number; height: number };
  color: string;
  border: CSSProperties;
  /** The pages that can be seen, counted from zero in this flow. Only these are drawn. */
  from: number;
  to: number;
  /** Keep just the edited edge mounted when someone scrolls many pages away. */
  editing: number | undefined;
  /** Changes when every line may have another height. */
  fresh: unknown;
  /** Of two rooms between paragraphs only the larger one counts. */
  larger: boolean;
}>();
const emit = defineEmits<{ laid: [layout: Laid] }>();
defineSlots<{
  default: () => unknown;
  behind: (props: { page: Page }) => unknown;
  edge: (props: { part: Part; page: Page }) => unknown;
}>();
const text = ref<HTMLElement>();
const visible = useVisible();
const laid = shallowRef<Laid>({ filled: [0], turns: [], on: [] });
const height = computed(() => px(props.paper.height)),
  step = computed(() => height.value + GAP),
  inner = computed(() => px(props.paper.left + props.paper.binding)),
  outer = computed(() => px(props.paper.right)),
  wide = computed(() => px(props.paper.width) - inner.value - outer.value);
const last = computed(() => props.pages.at(-1)!);
const page = (n: number): Page =>
  props.pages[n] ?? { ...last.value, n, kind: last.value.kind === 'first' ? 'usual' : last.value.kind };
const start = (n: number) => n * step.value + props.room(page(n)).top;
const count = computed(() => (props.on ? laid.value.filled.length : 1));
const total = computed(() => count.value * step.value - GAP);
/** The pages around those that can be seen, in steps, so that a short way does not change them. Only here do the words have to
 * stand in the right place. Something in the way of every line is slow when there are hundreds of pages. */
const STEP = 4;
const near = computed(() => Math.floor((props.from - 2) / STEP) * STEP),
  far = computed(() => Math.ceil((props.to + 2) / STEP) * STEP);
const isNear = (n: number) => n >= near.value && n <= far.value;
/** Between these heights there is no text. */
const bars = computed<Bar[]>(() =>
  props.on
    ? laid.value.turns.flatMap((t, n): Bar[] => {
        if (!isNear(n)) return [];
        const next = measured.get(props.blocks[t.item]!)?.lines[t.line] ?? 0;
        // Half a line of room, so that no small difference in measuring moves a line.
        // A block that begins the page has its own room. Its first line must not touch the bar, not even by a rounding.
        const end = start(n + 1) + t.room - (t.line ? 0 : 1);
        return [[Math.min(start(n) + t.from + Math.min(next / 2, 12), start(n + 1) - 1), end]];
      })
    : [],
);
const chain = computed(() => bars.value.map(([a, b], i) => [a - (bars.value[i - 1]?.[1] ?? start(0)), b - a] as const));
/** The room that tables and pictures leave before a page they do not fit on, that a block leaves when it begins a page, and that every
 * block leaves far away. */
const rooms = computed(() => {
  const found = new Map<Block, Room>();
  if (!props.on) return found;
  laid.value.turns.forEach((t, n) => {
    const b = props.blocks[t.item];
    const known = b && measured.get(b);
    // The first letters of a hanging line fit beside a bar, so a block that begins a page never relies on one.
    if (!known || (t.line && !known.object && isNear(n))) return;
    const own = found.get(b) ?? { push: 0, rows: {}, tail: 0, height: known.lines.reduce((sum, h) => sum + h, 0) };
    const more = Math.max(0, start(n + 1) + t.room - start(n) - t.from);
    if (t.line && !known.object) own.tail += more;
    else if (t.line) own.rows[t.line] = more;
    else own.push = more;
    own.height += more;
    found.set(b, own);
  });
  return found;
});
provide(roomKey, (b) => rooms.value.get(b));
const close = computed(() => {
  const { on } = laid.value,
    found = new Set<Block>();
  props.blocks.forEach((b, i) => {
    // It can go on to the page where the next one begins.
    if ((on[i] ?? 0) <= far.value + 1 && (on[i + 1] ?? Infinity) >= near.value) found.add(b);
  });
  return found;
});
provide(farKey, (b) => props.on && !close.value.has(b));

interface Measured {
  lines: number[];
  object: boolean;
}
let measured = new WeakMap<Block, Measured>();
let watching: ResizeObserver | undefined;
const seen = new WeakMap<Element, Block>();
function measure(el: HTMLElement, scale: number, top: number): Measured {
  const thing = el.querySelector<HTMLElement>('[data-thing]');
  if (thing) {
    const parts = [...thing.querySelectorAll('tr:not(.room), [data-row]')];
    const list = parts.length ? parts : [thing];
    watching?.observe(thing);
    return { object: true, lines: list.map((e) => e.getBoundingClientRect().height / scale) };
  }
  const words = el.querySelector<HTMLElement>('[data-lines]') ?? el;
  const own = bars.value.map(([a, b]): Bar => [top + a * scale, top + b * scale]);
  return { object: false, lines: linesOf(words, scale, own) };
}
function settle() {
  const root = text.value;
  // A tab can finish opening while hidden. Never cache its zero-height line boxes.
  if (!props.on || !root || !visible.value) return;
  const box = root.getBoundingClientRect(),
    scale = box.width / wide.value || 1;
  // Bars are counted from the top of the first page.
  const top = root.parentElement!.getBoundingClientRect().top;
  const els = root.querySelectorAll<HTMLElement>(':scope > [data-block]');
  if (els.length !== props.blocks.length) return;
  const items = props.blocks.map((b, i): Item => {
    let own = measured.get(b);
    if (!own) {
      own = measure(els[i]!, scale, top);
      if (own.object) seen.set(els[i]!.querySelector('[data-thing]')!, b);
      measured.set(b, own);
    }
    return { ...props.about(i), lines: own.lines };
  });
  const next = paginate(items, (n) => props.room(page(n)).height, props.larger);
  if (JSON.stringify(next) === JSON.stringify(laid.value)) return;
  laid.value = next;
  emit('laid', next);
}
function again() {
  measured = new WeakMap();
  settle();
}
watch([visible, () => props.blocks, () => props.pages, () => props.room, () => props.on], settle, { flush: 'post' });
watch([() => props.fresh, wide, () => props.on], again, { flush: 'post' });
onMounted(() => {
  if (typeof ResizeObserver !== 'undefined')
    watching = new ResizeObserver((list) => {
      let changed = false;
      for (const { target } of list) {
        const b = seen.get(target);
        if (!target.isConnected) watching?.unobserve(target);
        else if (b && measured.delete(b)) changed = true;
      }
      if (changed) settle();
    });
  void nextTick(settle);
});
onBeforeUnmount(() => watching?.disconnect());
const drawn = computed(() => props.pages.filter((p) => p.n === props.editing || (p.n >= props.from && p.n <= props.to)));
/** Pages of a book have the wider margin on the inner side. The words stay where they are and the paper moves. */
const shift = (p: Page) => (props.mirrored && !(p.number % 2) ? inner.value - outer.value : 0);
/** The covers move with the paper, but their words stay aligned with the body. */
function edgeStyle(p: Page): CSSProperties {
  const offset = shift(p);
  return { left: offset + 'px', paddingLeft: inner.value - offset + 'px', paddingRight: outer.value + offset + 'px' };
}
/** Something taller than a page goes on over its end. */
const over = (p: Page) => laid.value.filled[p.n]! > props.room(p).height + 1;
</script>
<template>
  <div :class="['flow', { on }]" :style="on ? { width: px(paper.width) + 'px', height: total + 'px' } : undefined">
    <template v-if="on">
      <div
        v-for="p of drawn"
        :key="p.n"
        class="sheet"
        :style="{ top: p.n * step + 'px', left: shift(p) + 'px', height: height + 'px', background: color, ...border }"
      >
        <slot name="behind" :page="p" />
      </div>
    </template>
    <div
      ref="text"
      class="text"
      :style="on ? { width: wide + 'px', marginLeft: inner + 'px', paddingTop: start(0) + 'px' } : undefined"
    >
      <template v-for="([before, bar], i) of chain" :key="i">
        <i class="body" :style="{ height: before + 'px' }" />
        <i class="bar" :style="{ height: bar + 'px' }" />
      </template>
      <slot />
    </div>
    <template v-if="on">
      <template v-for="p of drawn" :key="p.n">
        <div
          class="cover"
          :style="{
            top: p.n * step + 'px',
            ...edgeStyle(p),
            height: room(p).top + 'px',
            paddingTop: px(paper.head) + 'px',
          }"
        >
          <slot name="edge" part="headers" :page="p" />
        </div>
        <div
          class="cover foot"
          :style="{
            top: p.n * step + height - room(p).bottom + 'px',
            ...edgeStyle(p),
            height: room(p).bottom + 'px',
            paddingBottom: px(paper.foot) + 'px',
            background: over(p) ? 'none' : undefined,
          }"
        >
          <slot name="edge" part="footers" :page="p" />
        </div>
      </template>
    </template>
  </div>
</template>
<style scoped>
.flow {
  position: relative;
}
.text {
  display: flow-root;
  position: relative;
}
.body,
.bar {
  float: left;
  clear: both;
  width: 0;
}
.bar {
  width: 100%;
}
.sheet {
  position: absolute;
  inset-inline-end: 0;
  width: 100%;
  overflow: hidden;
  border-radius: 2px;
  box-shadow:
    0 0 0 1px #d5dce3,
    0 4px 16px rgb(21 40 33 / 12%);
}
/* Above the words, so that the colour of a long paragraph is not seen between two pages. */
.cover {
  position: absolute;
  z-index: 1;
  width: 100%;
  box-sizing: border-box;
  background: v-bind(color);
}
.foot {
  display: flex;
  flex-direction: column;
  justify-content: flex-end;
}
.cover:focus-within {
  z-index: 4;
}
</style>
