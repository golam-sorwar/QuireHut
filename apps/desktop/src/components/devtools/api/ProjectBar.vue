<script setup lang="ts">
import { computed, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import type { MenuEntry } from '@/components/work/action';
import { remembered } from '@/components/work/panels';
import { native } from '@/lib/bridge';
import type { IconName } from '@/lib/icons';
import { mock } from './mock';
import { useSession, type Area } from './session';
/** The parts of a project. A person can hide the ones they do not use. */
const { area, show } = useSession();
const all: { id: Area; name: string; icon: IconName }[] = [
  { id: 'requests', name: 'Requests', icon: 'code' },
  { id: 'environments', name: 'Environments', icon: 'braces' },
  { id: 'server', name: 'Mock server', icon: 'desktop' },
  { id: 'live', name: 'Live', icon: 'link' },
  { id: 'samples', name: 'Sample data', icon: 'table' },
  { id: 'history', name: 'History', icon: 'history' },
];
const parts = all.filter((p) => native || p.id !== 'live');
const away = remembered<string>('api.hidden', '');
const hidden = computed(() => new Set(away.value.split(' ').filter(Boolean)));
const shown = computed(() => parts.filter((p) => !hidden.value.has(p.id) || p.id === area.value || p.id === 'requests'));
function toggle(id: Area) {
  const next = new Set(hidden.value);
  if (!next.delete(id)) next.add(id);
  away.value = [...next].join(' ');
}
const menu = useTemplateRef<InstanceType<typeof ContextMenu>>('menu');
function choose(event: MouseEvent) {
  const entries: MenuEntry[] = parts
    .filter((p) => p.id !== 'requests')
    .map((p) => ({ label: p.name, icon: p.icon, checked: !hidden.value.has(p.id), run: () => toggle(p.id) }));
  void menu.value?.show(event, entries);
}
const bar = useTemplateRef<HTMLElement>('bar');
function keys(event: KeyboardEvent) {
  const tabs = [...bar.value!.querySelectorAll<HTMLElement>('[role="tab"]')];
  const at = tabs.indexOf(event.target as HTMLElement);
  const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: tabs.length - 1 }[event.key];
  if (at < 0 || to === undefined) return;
  event.preventDefault();
  tabs[(to + tabs.length) % tabs.length]!.focus();
}
const first = computed(() => (shown.value.some((p) => p.id === area.value) ? area.value : 'requests'));
</script>
<template>
  <nav ref="bar" class="bar" @contextmenu="choose" @keydown="keys">
    <div role="tablist" aria-label="Project tools" aria-orientation="vertical">
      <button
        v-for="part in shown"
        :key="part.id"
        type="button"
        role="tab"
        :title="part.name"
        :aria-label="part.name"
        :aria-selected="area === part.id"
        :tabindex="first === part.id ? 0 : -1"
        @click="show(part.id)"
      >
        <span class="icon"
          ><AppIcon :name="part.icon" :size="18" /><i v-if="part.id === 'server' && mock.port" class="on"
        /></span>
        <span class="name">{{ part.name }}</span>
      </button>
    </div>
    <ContextMenu ref="menu" label="Shown project tools" />
  </nav>
</template>
<style scoped>
.bar {
  flex: 0 0 88px;
  overflow: hidden auto;
  padding: 8px 4px;
  background: color-mix(in srgb, var(--sunken), var(--panel) 62%);
  border-right: 1px solid var(--line);
  scrollbar-width: thin;
}
[role='tablist'] {
  display: grid;
  gap: 4px;
}
button {
  display: grid;
  justify-items: center;
  gap: 4px;
  width: 100%;
  padding: 8px 0;
  color: var(--muted);
  background: none;
  border: 0;
  border-radius: var(--r);
  font-size: 12px;
  line-height: 16px;
  text-align: center;
  white-space: nowrap;
  cursor: pointer;
}
button:hover {
  color: var(--ink);
  background: var(--sunken);
}
button[aria-selected='true'] {
  color: var(--api-ink);
  background: var(--api-soft);
}
.icon {
  position: relative;
  display: grid;
}
.on {
  position: absolute;
  top: -3px;
  right: -5px;
  width: 8px;
  height: 8px;
  background: var(--action);
  border-radius: 50%;
}
/* Small windows keep the icons, and the tooltips say what they are. */
@container api (max-width: 760px) {
  .bar {
    flex-basis: 48px;
  }
  .name {
    display: none;
  }
  button {
    padding: 8px 0;
  }
}
@media (max-height: 560px) {
  .bar {
    flex-basis: 48px;
  }
  .name {
    display: none;
  }
  button {
    padding: 8px 0;
  }
}
</style>
