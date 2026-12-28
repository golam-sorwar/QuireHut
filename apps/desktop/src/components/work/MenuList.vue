<script setup lang="ts">
import { nextTick, ref, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { MenuEntry, WorkMenu } from './action';
const props = defineProps<{ items: readonly (MenuEntry & { path?: string })[]; nested?: boolean }>();
const emit = defineEmits<{ done: []; back: [] }>();
const list = useTemplateRef<HTMLElement>('list'),
  side = useTemplateRef<HTMLElement>('side');
const opened = ref(-1),
  place = ref({ top: '0px', left: '100%', right: 'auto' });
const buttons = () =>
  [...(list.value?.children ?? [])].filter((e): e is HTMLButtonElement => e instanceof HTMLButtonElement && !e.disabled);
function focus(at = 0) {
  buttons().at(at)?.focus();
}
defineExpose({ focus });
async function show(i: number, event: Event, enter = false) {
  const button = event.currentTarget as HTMLElement;
  if (opened.value !== i) {
    const box = list.value!.getBoundingClientRect();
    const flip = box.right + 250 > window.innerWidth && box.left > 250;
    const top = button.offsetTop - list.value!.scrollTop - 6;
    place.value = { top: top + 'px', left: flip ? 'auto' : '100%', right: flip ? '100%' : 'auto' };
    opened.value = i;
    await nextTick();
    const height = side.value?.offsetHeight ?? 0;
    const spare = window.innerHeight - 8 - box.top - height;
    if (top > spare) place.value = { ...place.value, top: Math.max(8 - box.top, spare) + 'px' };
  }
  if (enter) {
    await nextTick();
    side.value?.querySelector<HTMLButtonElement>('button:not([disabled])')?.focus();
  }
}
function hover(i: number, entry: MenuEntry, event: Event) {
  if ('items' in entry && !entry.disabled) void show(i, event);
  else opened.value = -1;
}
function choose(i: number, entry: MenuEntry, event: Event) {
  if ('items' in entry) {
    void show(i, event, true);
    return;
  }
  emit('done');
  entry.run();
}
function leave() {
  const i = opened.value;
  opened.value = -1;
  const menus = props.items.slice(0, i + 1).filter((e) => !e.disabled).length;
  focus(menus - 1);
}
function key(e: KeyboardEvent) {
  const all = buttons();
  const at = all.indexOf(e.target as HTMLButtonElement);
  if (e.key === 'ArrowDown') all[(at + 1) % all.length]?.focus();
  else if (e.key === 'ArrowUp') all.at(at <= 0 ? -1 : at - 1)?.focus();
  else if (e.key === 'Home') all[0]?.focus();
  else if (e.key === 'End') all.at(-1)?.focus();
  else if (e.key === 'ArrowRight' && all[at]?.dataset.more !== undefined) all[at]!.click();
  else if (e.key === 'ArrowLeft' && props.nested) emit('back');
  else return;
  e.preventDefault();
  e.stopPropagation();
}
</script>
<template>
  <div class="menu-list" @keydown="key">
    <div ref="list" class="entries scroll">
      <template v-for="(entry, i) in items" :key="entry.label + (entry.path ?? '')">
        <hr v-if="entry.divide && i" />
        <button
          type="button"
          :disabled="entry.disabled"
          :aria-label="entry.label"
          :aria-pressed="'checked' in entry && entry.checked !== undefined ? entry.checked : undefined"
          :aria-expanded="'items' in entry ? opened === i : undefined"
          :data-more="'items' in entry ? '' : undefined"
          @mousedown.prevent
          @pointerenter="hover(i, entry, $event)"
          @click="choose(i, entry, $event)"
        >
          <span class="mark"
            ><AppIcon v-if="'checked' in entry && entry.checked" name="check" :size="17" /><AppIcon
              v-else-if="entry.icon"
              :name="entry.icon"
              :size="17"
          /></span>
          <span class="words" :style="'look' in entry ? entry.look : undefined">{{ entry.label }}</span>
          <small v-if="entry.path">{{ entry.path }}</small>
          <kbd v-else-if="'keys' in entry && entry.keys">{{ entry.keys }}</kbd>
          <AppIcon v-else-if="'items' in entry" name="chevron" :size="15" />
        </button>
      </template>
    </div>
    <div v-if="opened >= 0 && items[opened] && 'items' in items[opened]!" ref="side" class="side" :style="place">
      <MenuList :items="(items[opened] as WorkMenu).items" nested @done="emit('done')" @back="leave" />
    </div>
  </div>
</template>
<style scoped>
.menu-list {
  position: relative;
  width: max-content;
}
.entries {
  display: grid;
  gap: 1px;
  min-width: 236px;
  max-height: min(70vh, 560px);
  padding: 6px;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
  box-shadow: var(--shadow-2);
  font-size: 13px;
}
.side {
  position: absolute;
  z-index: 1;
}
button {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-height: 30px;
  padding: 4px 10px 4px 6px;
  color: inherit;
  background: none;
  border: 0;
  border-radius: var(--r-s);
  line-height: 18px;
  text-align: left;
  white-space: nowrap;
}
button:hover:enabled,
button:focus-visible,
button[aria-expanded='true'] {
  color: var(--accent, var(--ink));
  background: var(--light, var(--sunken));
}
button:disabled {
  opacity: 0.45;
}
.mark {
  display: grid;
  flex: none;
  width: 20px;
  place-items: center;
}
.words {
  flex: 1;
}
kbd,
small {
  margin-left: 18px;
  color: var(--muted);
  font: inherit;
  font-size: 12px;
}
hr {
  width: 100%;
  margin: 4px 0;
  border: 0;
  border-top: 1px solid var(--line);
}
</style>
