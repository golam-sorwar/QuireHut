<script setup lang="ts">
import { computed, nextTick, ref, useTemplateRef } from 'vue';
import type { WorkAction } from './action';
import AppIcon from '@/components/AppIcon.vue';
const props = defineProps<{
  kind: 'sheet' | 'notes' | 'document' | 'api';
  name: string;
  state: string;
  menus: Record<string, readonly WorkAction[]>;
}>();
const tiles = { sheet: 'table', document: 'page', notes: 'book', api: 'code' } as const;
const available = computed(() => Object.entries(props.menus).filter(([, actions]) => actions.length));
const active = ref(''),
  query = ref('');
const options = computed(() => {
  const q = query.value.trim().toLowerCase();
  return q
    ? available.value.flatMap(([, a]) => a).filter((a) => a.label.toLowerCase().includes(q))
    : (props.menus[active.value] ?? []);
});
const box = useTemplateRef<HTMLElement>('box'),
  input = useTemplateRef<HTMLInputElement>('input');
let owner: HTMLElement | undefined;
function close() {
  if (!active.value) return;
  active.value = '';
  owner?.focus();
}
function toggle(name: string, event: MouseEvent) {
  if (active.value === name) {
    close();
    return;
  }
  owner = event.currentTarget as HTMLElement;
  active.value = name;
  query.value = '';
  void nextTick(() => input.value?.focus());
}
function run(action?: WorkAction) {
  if (!action || action.disabled) return;
  close();
  action.run();
}
function step(n: number) {
  const items = box.value?.querySelectorAll<HTMLElement>('input,.functions button:enabled');
  if (!items?.length) return;
  items[([...items].indexOf(document.activeElement as HTMLElement) + items.length + n) % items.length]?.focus();
}
function leave(e: FocusEvent) {
  if (!box.value?.contains(e.relatedTarget as Node | null)) active.value = '';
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
        <div
          ref="box"
          class="menu"
          @focusout="leave"
          @keydown.esc.stop.prevent="close"
          @keydown.down.prevent="step(1)"
          @keydown.up.prevent="step(-1)"
        >
          <button
            v-for="[title] of available"
            :key="title"
            type="button"
            :aria-expanded="title === active"
            @click="toggle(title, $event)"
          >
            {{ title }}
          </button>
          <div v-if="active" class="functions scroll">
            <input
              ref="input"
              v-model="query"
              type="search"
              class="input"
              aria-label="Find a function"
              placeholder="Find a function"
              @keydown.enter.prevent="run(options.find((x) => !x.disabled))"
            />
            <button v-for="a of options" :key="a.label" type="button" :disabled="a.disabled" @click="run(a)">
              {{ a.label }}
            </button>
            <span v-if="!options.length" class="muted">No matching functions.</span>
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
.menu button {
  background: none;
  color: inherit;
  padding: 2px 6px;
  border-radius: 5px;
  line-height: 18px;
  border: 0;
  text-align: left;
  cursor: pointer;
}
.menu button:hover,
.menu button[aria-expanded='true'] {
  background: var(--light);
  color: var(--accent);
}
.functions {
  position: absolute;
  top: 100%;
  left: 0;
  z-index: 20;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 10px;
  display: grid;
  gap: 4px;
  padding: 7px;
  box-shadow: var(--shadow-2);
  min-width: 236px;
  max-height: 55vh;
}
.functions button {
  padding: 7px 10px;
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
  .menu button {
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
    min-width: 200px;
  }
  .menu {
    flex-wrap: wrap;
  }
}
</style>
