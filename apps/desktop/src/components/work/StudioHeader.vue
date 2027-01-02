<script setup lang="ts">
import { computed, nextTick, onActivated, onDeactivated, provide, ref, useId, useTemplateRef, watch, watchEffect } from 'vue';
import { actions, activeId, palette } from '@/lib/store';
import { useVisible } from '@/lib/shortcuts';
import { flatten, type MenuEntry, type WorkAction } from './action';
import { useDismiss } from './dismiss';
import { remembered } from './panels';
import AppIcon from '@/components/AppIcon.vue';
import MenuList from './MenuList.vue';
const props = defineProps<{
  kind: 'video' | 'audio' | 'capture' | 'sheet' | 'notes' | 'document' | 'api' | 'pdf';
  name: string;
  state: string;
  menus: Record<string, readonly MenuEntry[]>;
  findTools?: (query: string) => (WorkAction & { path: string })[];
  needsChoice?: (query: string) => boolean;
}>();
provide('studio-all-tools', remembered<boolean>('tools.' + props.kind, false));
const id = useId();
const tiles = {
  video: 'video',
  audio: 'audio',
  pdf: 'doc',
  capture: 'crop',
  sheet: 'table',
  document: 'page',
  notes: 'book',
  api: 'code',
} as const;
const available = computed(() => Object.entries(props.menus).filter(([, entries]) => entries.length));
const commands = computed(() => available.value.flatMap(([title, entries]) => flatten(entries, title)));
const visible = useVisible(),
  live = ref(true);
onActivated(() => (live.value = true));
onDeactivated(() => (live.value = false));
watchEffect((cleanup) => {
  if (!palette.value || !live.value || !visible.value) return;
  const tab = activeId.value;
  const list = commands.value
    .filter((a) => !a.disabled && !a.catalogue)
    .map((a) => ({
      label: a.label,
      icon: a.icon ?? tiles[props.kind],
      words: a.path,
      run: a.run,
    }));
  actions.set(tab, list);
  cleanup(() => {
    if (actions.get(tab) === list) actions.delete(tab);
  });
});
const active = ref(''),
  searching = ref(false),
  query = ref('');
const searchTitle = computed(() => (props.findTools ? 'Find a tool' : 'Find a function'));
const matches = computed(() => {
  const words = query.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const local = commands.value.filter(
    (a) => !a.catalogue && words.every((w) => (a.path + ' ' + a.label).toLowerCase().includes(w)),
  );
  const exact = props.findTools && local.find((a) => a.label.toLowerCase() === words.join(' '));
  const results = exact ? [exact] : [...(props.findTools?.(query.value) ?? []), ...local];
  return results.map((a) => ({ ...a, divide: false })).slice(0, 12);
});
const box = useTemplateRef<HTMLElement>('box'),
  popup = useTemplateRef<HTMLElement>('popup'),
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
function position() {
  if (!owner || !box.value || !popup.value) return;
  const bounds = box.value.getBoundingClientRect();
  const end = window.innerWidth - bounds.left - popup.value.offsetWidth - 8;
  left.value = Math.min(owner.offsetLeft, end) + 'px';
  popup.value.style.setProperty('--menu-space', window.innerHeight - bounds.bottom - 10 + 'px');
}
watch(popup, (panel, _, cleanup) => {
  if (!panel) return;
  window.addEventListener('resize', position);
  cleanup(() => window.removeEventListener('resize', position));
});
function open(name: string, button: HTMLElement) {
  from(button);
  searching.value = false;
  active.value = name;
  void nextTick(() => {
    position();
    list.value?.focus();
  });
}
function toggle(name: string, event: Event) {
  if (active.value === name) close();
  else open(name, event.currentTarget as HTMLElement);
}
/** Where the pointer last moved in this header, also beside the titles and in an open menu. */
let moved = '';
const spot = (event: Event) => (event as MouseEvent).clientX + ',' + (event as MouseEvent).clientY;
function slide(name: string, event: Event) {
  // Moving along the row follows the pointer once a menu is open, as in other programs.
  // A file that is still being opened gets more menus. A title that came under a pointer at rest takes nothing over.
  if (active.value && active.value !== name && spot(event) !== moved) open(name, event.currentTarget as HTMLElement);
}
// What is open stays below its title or below the search button when the titles before it change.
watch(
  () => available.value.map(([title]) => title).join(),
  () => {
    if (active.value && !owner?.isConnected) hide();
    else position();
  },
  { flush: 'post' },
);
function search(event: Event) {
  if (searching.value) {
    close();
    return;
  }
  from(event.currentTarget as HTMLElement);
  active.value = query.value = '';
  searching.value = true;
  void nextTick(() => {
    position();
    input.value?.focus();
  });
}
function searchKey(event: KeyboardEvent) {
  if (event.key === 'Escape') event.stopPropagation();
  if (event.isComposing || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  if (event.key === 'Enter') {
    if (props.needsChoice?.(query.value) && matches.value.length > 1) {
      list.value?.focus();
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    const action = matches.value.find((a) => !a.disabled);
    if (!action) return;
    close();
    action.run();
  } else if (event.key === 'ArrowDown' && list.value) list.value.focus();
  else if (event.key === 'Escape') close();
  else return;
  event.preventDefault();
  event.stopPropagation();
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
  <header class="studio-head" :data-studio="kind" @pointermove="moved = spot($event)">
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
              :aria-controls="title === active ? id : undefined"
              @pointerenter="slide(title, $event)"
              @click="toggle(title, $event)"
            >
              {{ title }}
            </button>
            <button
              v-if="available.length"
              type="button"
              class="search"
              :title="searchTitle"
              :aria-label="searchTitle"
              :aria-expanded="searching"
              :aria-controls="searching ? id : undefined"
              @click="search"
            >
              <AppIcon name="search" :size="15" />
            </button>
          </div>
          <div
            v-if="active"
            :id="id"
            ref="popup"
            role="group"
            :aria-label="active"
            class="functions"
            :style="{ left }"
            @keydown.left.prevent="step(-1)"
            @keydown.right.prevent="step(1)"
          >
            <MenuList ref="list" :key="active" :items="menus[active] ?? []" @done="close" />
          </div>
          <div v-else-if="searching" :id="id" ref="popup" class="functions finder" :style="{ left }">
            <input
              ref="input"
              v-model="query"
              type="search"
              class="input"
              :aria-label="findTools ? 'Tool name' : 'Function name'"
              :placeholder="findTools ? 'Try “split” or “PDF to Word”' : 'Try “bold” or “freeze”'"
              @keydown="searchKey"
            />
            <MenuList v-if="matches.length" ref="list" :items="matches" @done="close" />
            <p v-else-if="query.trim()" class="muted" role="status">
              {{ findTools ? 'No matching tools.' : 'No matching functions.' }}
            </p>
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
  flex: none;
  min-width: 0;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
  color: var(--ink);
  font-size: var(--text);
  container-type: inline-size;
}
.identity,
.name,
.menu,
.commands,
.main-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}
.identity {
  min-height: var(--head);
  padding: var(--gap-1) var(--gap-4);
}
.tile {
  display: grid;
  place-items: center;
  flex: none;
  width: 38px;
  height: 38px;
  border-radius: var(--r);
  background: linear-gradient(135deg, var(--start), var(--end));
  color: white;
}
.caption {
  flex: 1;
  min-width: 0;
}
.name h1 {
  font-size: var(--text-l);
  font-weight: 600;
  line-height: 24px;
  margin: 0;
  letter-spacing: -0.3px;
}
.name span {
  font-size: var(--text-s);
}
.menu {
  gap: 1px;
  margin-left: -4px;
  position: relative;
}
.titles {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
}
.titles button {
  min-height: 28px;
  min-width: 28px;
  background: none;
  color: inherit;
  padding: 2px 8px;
  border-radius: var(--r-s);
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
  place-items: center;
}
.functions {
  position: absolute;
  top: calc(100% + 2px);
  z-index: 20;
}
.finder {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
  width: min(340px, 100vw - 16px);
  padding: 8px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r);
  box-shadow: var(--shadow-2);
}
.finder :deep(.menu-list) {
  width: 100%;
}
.finder :deep(.entries) {
  min-width: 0;
  max-height: min(70vh, 560px, var(--menu-space) - 60px);
  padding: 0;
  border: 0;
  box-shadow: none;
}
.finder p {
  margin: 4px 8px;
}
.main-actions {
  margin-left: auto;
  justify-content: flex-end;
  min-width: 0;
}
.commands {
  min-height: 44px;
  max-height: max(84px, 25vh);
  align-items: safe center;
  background: color-mix(in srgb, var(--sunken), var(--panel) 22%);
  padding: 4px 8px;
  gap: 4px;
  border-radius: var(--r);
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
  margin: 0 4px;
}
@container (max-width:980px) {
  .name span {
    flex-shrink: 0;
    max-width: 46%;
  }
  .identity {
    padding-inline: 12px;
    gap: 8px;
  }
  .commands {
    margin-inline: 8px;
  }
  .main-actions {
    gap: 4px;
  }
  .titles button {
    padding-inline: 4px;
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
    flex-basis: 100%;
  }
  .main-actions {
    flex-wrap: wrap;
    max-width: 100%;
  }
}
/* A low window, such as a small one at 200% zoom, keeps its height for the work: the actions sit beside the name,
   and the tools stay in one row that scrolls until all of them are asked for. */
@media (max-height: 420px) {
  .identity {
    min-height: 0;
    padding-block: 2px;
    row-gap: 0;
  }
  .tile {
    display: none;
  }
  .caption {
    display: contents;
  }
  .name {
    flex: 1;
    min-width: 0;
  }
  .identity {
    flex-wrap: wrap;
  }
  .main-actions {
    flex-wrap: nowrap;
  }
  .main-actions :deep(.btn) {
    min-height: 28px;
    padding-inline: 8px;
  }
  .menu {
    order: 1;
    flex: 1 0 100%;
  }
  .commands {
    min-height: 0;
    margin-bottom: 4px;
    padding-block: 2px;
    /* A tool that takes the focus stops short of the button at the end of the row. */
    scroll-padding-inline-end: 52px;
  }
  .commands :deep(.tool-row:not(.all)) {
    flex-wrap: nowrap;
  }
}
</style>
