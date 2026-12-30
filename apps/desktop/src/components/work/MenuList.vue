<script setup lang="ts">
import { nextTick, ref, useId, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import type { MenuEntry, WorkMenu } from './action';
const props = defineProps<{ items: readonly (MenuEntry & { path?: string; key?: string })[]; nested?: boolean }>();
const emit = defineEmits<{ done: []; back: [] }>();
const id = useId();
const list = useTemplateRef<HTMLElement>('list'),
  side = useTemplateRef<HTMLElement>('side');
const opened = ref(-1),
  place = ref({ top: '0px', left: '100%' });
const buttons = () =>
  [...(list.value?.children ?? [])].filter((e): e is HTMLButtonElement => e instanceof HTMLButtonElement && !e.disabled);
function focus(at = 0) {
  (buttons().at(at) ?? list.value)?.focus();
}
defineExpose({ focus });
async function show(i: number, event: Event, enter = false) {
  const button = event.currentTarget as HTMLElement;
  if (opened.value !== i) {
    const box = list.value!.getBoundingClientRect();
    const top = button.offsetTop - list.value!.scrollTop - 6;
    opened.value = i;
    await nextTick();
    if (!side.value || opened.value !== i) return;
    const { offsetWidth: width, offsetHeight: height } = side.value;
    const end = window.innerWidth - 8 - width;
    const start = box.right <= end ? box.right : box.left - width;
    place.value = {
      left: Math.max(8, start < 8 ? end : start) - box.left + 'px',
      top: Math.max(8 - box.top, Math.min(top, window.innerHeight - 8 - box.top - height)) + 'px',
    };
  }
  if (enter) {
    await nextTick();
    const child = side.value?.querySelector<HTMLElement>('.entries');
    (child?.querySelector<HTMLButtonElement>('button:not([disabled])') ?? child)?.focus();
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
  if (e.defaultPrevented || e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return;
  const all = buttons();
  const at = all.indexOf(e.target as HTMLButtonElement);
  if (e.key === 'ArrowDown') all[(at + 1) % all.length]?.focus();
  else if (e.key === 'ArrowUp') all.at(at <= 0 ? -1 : at - 1)?.focus();
  else if (e.key === 'Home') all[0]?.focus();
  else if (e.key === 'End') all.at(-1)?.focus();
  else if (e.key === 'ArrowRight' && all[at]?.dataset.more !== undefined) all[at]!.click();
  else if (e.key === 'Escape' && opened.value >= 0) leave();
  else if ((e.key === 'ArrowLeft' || e.key === 'Escape') && props.nested) emit('back');
  else if (e.key.length === 1 && e.key !== ' ') {
    const ordered = [...all.slice(at + 1), ...all.slice(0, at + 1)];
    const next = ordered.find((button) =>
      button.getAttribute('aria-label')?.toLocaleLowerCase().startsWith(e.key.toLocaleLowerCase()),
    );
    if (!next) return;
    next.focus();
  } else return;
  e.preventDefault();
  e.stopPropagation();
}
</script>
<template>
  <div class="menu-list" @keydown="key">
    <div ref="list" class="entries scroll" tabindex="-1">
      <template v-for="(entry, i) in items" :key="entry.key ?? entry.label + (entry.path ?? '')">
        <hr v-if="entry.divide && i" />
        <button
          type="button"
          :disabled="entry.disabled"
          :aria-label="entry.label"
          :aria-describedby="entry.path || ('keys' in entry && entry.keys) ? `${id}-${i}` : undefined"
          :aria-pressed="'checked' in entry && entry.checked !== undefined ? entry.checked : undefined"
          :aria-expanded="'items' in entry ? opened === i : undefined"
          :aria-controls="'items' in entry && opened === i ? id : undefined"
          :data-more="'items' in entry ? '' : undefined"
          @mousedown.prevent
          @pointermove="hover(i, entry, $event)"
          @focus="opened !== i && (opened = -1)"
          @click="choose(i, entry, $event)"
        >
          <span class="mark">
            <AppIcon v-if="entry.icon" :name="entry.icon" :size="18" />
            <AppIcon v-else-if="'checked' in entry && entry.checked" name="check" :size="17" />
          </span>
          <span class="words" :style="'look' in entry ? entry.look : undefined">{{ entry.label }}</span>
          <AppIcon v-if="entry.icon && 'checked' in entry && entry.checked" name="check" :size="17" />
          <small v-if="entry.path" :id="`${id}-${i}`"
            >{{ entry.path }}<kbd v-if="'keys' in entry && entry.keys">{{ entry.keys }}</kbd></small
          >
          <kbd v-else-if="'keys' in entry && entry.keys" :id="`${id}-${i}`">{{ entry.keys }}</kbd>
          <AppIcon v-else-if="'items' in entry" name="chevron" :size="15" />
        </button>
      </template>
    </div>
    <div
      v-if="opened >= 0 && items[opened] && 'items' in items[opened]!"
      :id="id"
      ref="side"
      role="group"
      :aria-label="items[opened]!.label"
      class="side"
      :style="place"
    >
      <MenuList :items="(items[opened] as WorkMenu).items" nested @done="emit('done')" @back="leave" />
    </div>
  </div>
</template>
<style scoped>
.menu-list {
  position: relative;
  width: max-content;
  max-width: calc(100vw - 16px);
}
.entries {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 1px;
  min-width: min(236px, 100vw - 16px);
  max-height: min(70vh, 560px, var(--menu-space, 100vh));
  padding: 8px;
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
  box-shadow: var(--shadow-2);
  font-size: 13px;
}
.side {
  position: absolute;
  width: max-content;
  z-index: 1;
}
button {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  min-height: 32px;
  padding: 4px 12px 4px 8px;
  color: inherit;
  background: none;
  border: 0;
  border-radius: var(--r-s);
  line-height: 18px;
  text-align: left;
  overflow-wrap: anywhere;
}
button:hover:enabled,
button:focus-visible,
button[aria-expanded='true'] {
  color: var(--accent, var(--ink));
  background: var(--light, var(--sunken));
}
button:focus-visible {
  outline-offset: -2px;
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
  min-width: 0;
}
kbd,
small {
  max-width: 45%;
  margin-left: 8px;
  color: var(--muted);
  font: inherit;
  font-size: 12px;
  text-align: right;
}
small kbd {
  display: block;
  margin: 0;
  max-width: none;
}
hr {
  width: 100%;
  margin: 4px 0;
  border: 0;
  border-top: 1px solid var(--line);
}
</style>
