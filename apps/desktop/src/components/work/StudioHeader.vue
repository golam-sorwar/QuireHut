<script setup lang="ts">
import { computed, nextTick, ref, useTemplateRef } from 'vue';
import { flatten, type MenuEntry } from './action';
import { useDismiss } from './dismiss';
import AppIcon from '@/components/AppIcon.vue';
import MenuList from './MenuList.vue';
const props = defineProps<{
  kind: 'sheet' | 'notes' | 'document' | 'api';
  name: string;
  state: string;
  menus: Record<string, readonly MenuEntry[]>;
}>();
const tiles = { sheet: 'table', document: 'page', notes: 'book', api: 'code' } as const;
const available = computed(() => Object.entries(props.menus).filter(([, entries]) => entries.length));
const active = ref(''),
  searching = ref(false),
  query = ref('');
const matches = computed(() => {
  const words = query.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  return available.value
    .flatMap(([title, entries]) => flatten(entries, title))
    .filter((a) => words.every((w) => (a.path + ' ' + a.label).toLowerCase().includes(w)))
    .map((a) => ({ ...a, divide: false }))
    .slice(0, 12);
});
const box = useTemplateRef<HTMLElement>('box'),
  input = useTemplateRef<HTMLInputElement>('input'),
  list = useTemplateRef<InstanceType<typeof MenuList>>('list');
const left = ref('0px');
let owner: HTMLElement | undefined;
function hide() {
  active.value = '';
  searching.value = false;
}
function close() {
  if (!active.value && !searching.value) return;
  hide();
  owner?.focus();
}
useDismiss(
  () => !!active.value || searching.value,
  () => [box.value],
  hide,
);
function from(button: HTMLElement) {
  owner = button;
  left.value = button.offsetLeft + 'px';
}
function open(name: string, button: HTMLElement) {
  from(button);
  searching.value = false;
  active.value = name;
  void nextTick(() => list.value?.focus());
}
function toggle(name: string, event: Event) {
  if (active.value === name) close();
  else open(name, event.currentTarget as HTMLElement);
}
function slide(name: string, event: Event) {
  // Moving along the row follows the pointer once a menu is open, as in other programs.
  if (active.value && active.value !== name) open(name, event.currentTarget as HTMLElement);
}
function search(event: Event) {
  if (searching.value) {
    close();
    return;
  }
  from(event.currentTarget as HTMLElement);
  active.value = query.value = '';
  searching.value = true;
  void nextTick(() => input.value?.focus());
}
function enter() {
  const action = matches.value.find((a) => !a.disabled);
  if (!action) return;
  close();
  action.run();
}
function step(n: number) {
  const titles = [...(box.value?.querySelectorAll<HTMLElement>('.titles > button') ?? [])];
  const at = titles.indexOf(active.value && owner ? owner : (document.activeElement as HTMLElement));
  if (at < 0) return;
  const next = titles[(at + titles.length + n) % titles.length]!;
  next.focus();
  if (active.value) {
    if (next.dataset.title) open(next.dataset.title, next);
    else hide();
  }
}
function down(event: Event) {
  const button = (event.target as HTMLElement).closest<HTMLElement>('[data-title]');
  if (!active.value && button) open(button.dataset.title!, button);
}
</script>
<template>
  <header class="studio-head" :data-studio="kind">
    <div class="identity">
      <div class="tile"><AppIcon :name="tiles[kind]" /></div>
      <div class="caption">
        <div class="name">
          <slot name="name"
            ><h1 class="clip" :title="name">{{ name }}</h1></slot
          >
          <span class="clip muted" :title="state" role="status">{{ state }}</span>
        </div>
        <div ref="box" class="menu" @keydown.esc.stop.prevent="close">
          <div
            class="titles"
            role="group"
            :aria-label="name + ' menus'"
            @keydown.left.prevent="step(-1)"
            @keydown.right.prevent="step(1)"
            @keydown.down.prevent="down"
          >
            <button
              v-for="[title] of available"
              :key="title"
              type="button"
              :data-title="title"
              :aria-expanded="title === active"
              @pointerenter="slide(title, $event)"
              @click="toggle(title, $event)"
            >
              {{ title }}
            </button>
            <button
              v-if="available.length"
              type="button"
              class="search"
              title="Find a function"
              aria-label="Find a function"
              :aria-expanded="searching"
              @click="search"
            >
              <AppIcon name="search" :size="15" />
            </button>
          </div>
          <div
            v-if="active"
            class="functions"
            :style="{ left }"
            @keydown.left.prevent="step(-1)"
            @keydown.right.prevent="step(1)"
          >
            <MenuList ref="list" :key="active" :items="menus[active] ?? []" @done="close" />
          </div>
          <div v-else-if="searching" class="functions finder" :style="{ left }">
            <input
              ref="input"
              v-model="query"
              type="search"
              class="input"
              aria-label="Function name"
              placeholder="Try “bold” or “freeze”"
              @keydown.enter.prevent="enter"
              @keydown.down.prevent="list?.focus()"
            />
            <MenuList v-if="matches.length" ref="list" :items="matches" @done="close" />
            <p v-else-if="query.trim()" class="muted" role="status">No matching functions.</p>
          </div>
        </div>
      </div>
      <slot name="center" />
      <div class="main-actions"><slot name="actions" /></div>
    </div>
    <div class="commands" role="group" :aria-label="name + ' tools'"><slot name="toolbar" /></div>
  </header>
</template>
<style scoped>
.studio-head {
  --start: #1fa06b;
  --end: #0c6645;
  --light: #e3f0ea;
  --ink-active: #0d553e;
  --accent: var(--ink-active);
  flex: none;
  min-width: 0;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
  color: var(--ink);
  font-size: 13px;
  container-type: inline-size;
}
[data-studio='notes'] {
  --start: #e98a2b;
  --end: #a84d10;
  --light: #fdf1dc;
  --ink-active: #8a5200;
}
[data-studio='document'] {
  --start: #4b82f5;
  --end: #2350bd;
  --light: #e6edff;
  --ink-active: #2350bd;
}
[data-studio='api'] {
  --start: #9270f4;
  --end: #5d3bc4;
  --light: #efeafd;
  --ink-active: #42289c;
}
[data-theme='dark'] .studio-head {
  --accent: color-mix(in srgb, var(--start), white 55%);
  --light: color-mix(in srgb, var(--panel), var(--start) 26%);
}
[data-theme='contrast'] .studio-head {
  --accent: var(--ink);
  --light: var(--tint);
}
.identity,
.name,
.menu,
.commands,
.main-actions {
  display: flex;
  align-items: center;
  gap: 10px;
}
.identity {
  min-height: 62px;
  padding: 5px 16px;
}
.tile {
  display: grid;
  place-items: center;
  flex: none;
  width: 38px;
  height: 38px;
  border-radius: 10px;
  background: linear-gradient(135deg, var(--start), var(--end));
  color: white;
}
.caption {
  flex: 1;
  min-width: 0;
}
.name h1 {
  font-size: 17px;
  font-weight: 600;
  line-height: 24px;
  margin: 0;
  letter-spacing: -0.3px;
}
.name span {
  font-size: 12px;
}
.menu {
  gap: 1px;
  margin-left: -5px;
  position: relative;
}
.titles {
  display: flex;
  align-items: center;
}
.titles button {
  background: none;
  color: inherit;
  padding: 2px 7px;
  border-radius: 5px;
  line-height: 18px;
  border: 0;
  cursor: pointer;
}
.titles button:hover,
.titles button[aria-expanded='true'] {
  background: var(--light);
  color: var(--accent);
}
.search {
  display: grid;
  height: 22px;
  place-items: center;
}
.functions {
  position: absolute;
  top: calc(100% + 2px);
  z-index: 20;
}
.finder {
  display: grid;
  gap: 6px;
  width: 340px;
  padding: 8px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 10px;
  box-shadow: var(--shadow-2);
}
.finder :deep(.menu-list) {
  width: 100%;
}
.finder :deep(.entries) {
  padding: 0;
  border: 0;
  box-shadow: none;
}
.finder p {
  margin: 4px 6px;
}
.main-actions {
  margin-left: auto;
  justify-content: flex-end;
  min-width: 0;
}
.commands {
  min-height: 44px;
  background: color-mix(in srgb, var(--sunken), var(--panel) 22%);
  padding: 4px 8px;
  gap: 4px;
  border-radius: 12px;
  margin: 0 12px 8px;
  overflow-x: auto;
  scrollbar-width: thin;
  white-space: nowrap;
}
.commands :deep(button) {
  flex: none;
  min-height: 32px;
  font-size: 13px;
}
.commands :deep(button[aria-pressed='true']) {
  background: var(--panel);
  color: var(--accent);
  box-shadow: var(--shadow-1);
}
.commands :deep(.separator) {
  height: 20px;
  flex: none;
  width: 1px;
  background: var(--line);
  margin: 0 5px;
}
@container (max-width:980px) {
  .name span {
    flex-shrink: 0;
    max-width: 46%;
  }
  .identity {
    padding-inline: 10px;
    gap: 6px;
  }
  .commands {
    margin-inline: 8px;
  }
  .main-actions {
    gap: 5px;
  }
  .titles button {
    padding-inline: 5px;
  }
}
@container (max-width:640px) {
  .tile {
    display: none;
  }
  .identity {
    flex-wrap: wrap;
  }
  .caption {
    min-width: 200px;
  }
  .titles {
    flex-wrap: wrap;
  }
}
</style>
