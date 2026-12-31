<script setup lang="ts">
import {
  computed,
  inject,
  nextTick,
  onBeforeUnmount,
  onMounted,
  onUpdated,
  provide,
  readonly,
  ref,
  shallowRef,
  useTemplateRef,
} from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { fitting, toolRow, type Group } from './tools';
/** The one row of tools below the menus. Groups that do not fit wait behind “Show all tools”. */
const row = useTemplateRef<HTMLElement>('row'),
  all = inject('studio-all-tools', ref(false)),
  hidden = ref(false);
const groups = shallowRef<Group[]>([]);
const open = computed(() => all.value && hidden.value);
provide(toolRow, {
  all: readonly(open),
  add(group) {
    groups.value = [...groups.value, group];
    later();
    return () => (groups.value = groups.value.filter((g) => g !== group));
  },
});
// Slotted controls can be replaced or disabled without a render of the row itself.
let current: HTMLElement | undefined;
function controls() {
  return [...(row.value?.querySelectorAll<HTMLElement>('button, select, input, textarea') ?? [])];
}
function available(el: HTMLElement) {
  return (
    !el.matches(':disabled, [aria-disabled=true], [type=hidden]') &&
    !el.closest('.tool-row [hidden], .tool-row [inert]') &&
    (el.checkVisibility?.({ visibilityProperty: true }) ?? !!el.getClientRects().length)
  );
}
function tabStop() {
  const tools = controls();
  const previous = current;
  const active = document.activeElement as HTMLElement;
  if (tools.includes(active)) current = active;
  if (!current || !tools.includes(current) || !available(current)) {
    current = previous ? tools.findLast(available) : tools.find(available);
  }
  for (const tool of tools) {
    const stop = tool === current ? 0 : -1;
    if (tool.getAttribute('tabindex') !== String(stop)) tool.tabIndex = stop;
  }
  if (previous && active === previous && current !== previous) current?.focus();
}
function move(e: KeyboardEvent) {
  if (e.defaultPrevented || e.altKey || e.metaKey || e.ctrlKey || e.isComposing) return;
  const from = e.target as HTMLElement;
  // Fields use the arrows, Home and End themselves. Tab continues past the field in either direction.
  const field = from.matches('input, select, textarea');
  if (field ? e.key !== 'Tab' : e.shiftKey || !['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End'].includes(e.key))
    return;
  const tools = controls().filter(available);
  const at = tools.indexOf(from);
  if (at < 0) return;
  const by = e.key === 'ArrowLeft' || e.key === 'ArrowUp' || e.shiftKey ? -1 : 1;
  let next = at + by;
  if (e.key === 'Home') next = 0;
  else if (e.key === 'End') next = tools.length - 1;
  else if (!field) next = (next + tools.length) % tools.length;
  const target = tools[next];
  if (!target) return;
  e.preventDefault();
  e.stopPropagation();
  target.focus();
}
/** The button that shows the rest, with a little room around it. */
const MORE = 31;
/** A line with its margins and the gap. The open row hides it, but it counts, or the row would open and close in turn. */
const LINE = 10;
function measure() {
  const room = row.value?.clientWidth ?? 0;
  // Nothing has a size before the page is laid out, or in a tab that is not shown.
  if (!room) return;
  const sizes = groups.value.map((g) => ({ rank: g.rank, width: g.width() + 1 }));
  // Tools outside a group always stay, so their room is taken first. An empty stretch gives way.
  for (const el of row.value!.children)
    if (!el.matches('.tool-group, .more, .grow'))
      sizes.push({ rank: 0, width: el.matches('.separator') ? LINE : (el as HTMLElement).offsetWidth + 1 });
  let gone = fitting(sizes, room);
  if (gone.size) gone = fitting(sizes, room - MORE);
  groups.value.forEach((g, i) => (g.shown.value = !gone.has(sizes[i]!.rank)));
  hidden.value = !!gone.size;
  // If a resize folds the focused tool or removes the overflow button, keep the keyboard in the row.
  const held = document.activeElement;
  if (held instanceof HTMLElement && row.value?.contains(held)) {
    void nextTick(() => {
      if (available(held) || (document.activeElement !== document.body && document.activeElement !== held)) return;
      controls().findLast(available)?.focus();
    });
  }
}
let frame = 0;
/** Once for each picture on the screen. Measuring changes the row, which would otherwise ask for the next measure. */
function later() {
  frame ||= requestAnimationFrame(() => {
    frame = 0;
    measure();
    tabStop();
  });
}
let watcher: ResizeObserver | undefined;
const changes = new MutationObserver(() => {
  tabStop();
  later();
});
onMounted(() => {
  measure();
  tabStop();
  changes.observe(row.value!, {
    subtree: true,
    childList: true,
    attributeFilter: ['disabled', 'aria-disabled', 'hidden', 'style', 'inert'],
  });
  if (typeof ResizeObserver === 'undefined') return;
  watcher = new ResizeObserver(later);
  watcher.observe(row.value!);
});
onUpdated(later);
onBeforeUnmount(() => {
  changes.disconnect();
  watcher?.disconnect();
  cancelAnimationFrame(frame);
});
</script>
<template>
  <div ref="row" class="tool-row" :class="{ all: open }" role="toolbar" aria-label="Tools" @focusin="tabStop" @keydown="move">
    <slot />
    <button
      v-if="hidden"
      type="button"
      class="btn quiet more"
      :title="all ? 'Show fewer tools' : 'Show all tools'"
      :aria-label="all ? 'Show fewer tools' : 'Show all tools'"
      :aria-expanded="all"
      @click="all = !all"
    >
      <AppIcon :name="all ? 'up' : 'more'" :size="18" />
    </button>
  </div>
</template>
<style scoped>
.tool-row {
  display: flex;
  flex: 1;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--gap-1) 1px;
  min-width: 0;
}
.more {
  margin-left: auto;
}
.tool-row :deep(.btn.more) {
  background: var(--sunken);
}
.tool-row.all :deep(.separator) {
  display: none;
}
.tool-row :deep(.btn) {
  min-width: 28px;
  padding: 0 4px;
  color: inherit;
  background: transparent;
  border-color: transparent;
  box-shadow: none;
}
.tool-row :deep(.btn.drop) {
  padding: 0 var(--gap-1);
}
.tool-row :deep(.btn:hover:enabled),
.tool-row :deep(.btn[aria-expanded='true']) {
  background: var(--panel);
}
.tool-row :deep(.btn[aria-pressed='true']) {
  color: var(--accent);
  background: var(--panel);
  box-shadow: var(--shadow-1);
}
.tool-row :deep(.separator) {
  margin: 0 4px;
}
.tool-row :deep(:is(select, input[type='number'])) {
  flex: none;
  height: 30px;
  padding: 0 var(--gap-1);
  color: inherit;
  background: transparent;
  border: 1px solid transparent;
  border-radius: var(--r-s);
  font: var(--text) var(--font);
}
.tool-row :deep(select:hover:enabled) {
  background: var(--panel);
}
.tool-row :deep(input[type='number']) {
  width: 40px;
  padding: 0 2px;
  border-color: var(--line-strong);
  text-align: center;
  appearance: textfield;
}
.tool-row :deep(input[type='number']::-webkit-inner-spin-button) {
  display: none;
}
.tool-row :deep(:is(select, input):disabled) {
  opacity: 0.45;
}
/* In a low window the row scrolls sideways, and the way to the rest stays in sight. */
@media (max-height: 420px) {
  .tool-row:not(.all) :deep(.tool-group) {
    flex-wrap: nowrap;
    max-width: none;
  }
  .tool-row:not(.all) .more {
    position: sticky;
    /* Past the padding of the bar, so that no half tool shows beside it. */
    right: calc(-1 * var(--gap-2));
    z-index: 1;
    min-width: 36px;
    border-radius: 0;
    box-shadow: -8px 0 8px var(--sunken);
  }
}
</style>
