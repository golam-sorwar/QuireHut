<script setup lang="ts">
import { nextTick, shallowRef, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import type { MenuEntry } from '@/components/work/action';
import { remembered } from '@/components/work/panels';
import { label } from '@/lib/shortcuts';
import SplitLine from './SplitLine.vue';
import { useSession } from './session';
import type { TreeRow } from './tree';
/** The requests of the project in their folders. */
const {
  project,
  selected,
  groups,
  hidden,
  query,
  searching,
  editing,
  list,
  sidebar,
  landing,
  finding,
  choose,
  move,
  addRequest,
  removeRequest,
  duplicate,
  edit,
  folderDialog,
  drop,
} = useSession();
const width = remembered('api.listWidth', 236);
const box = useTemplateRef<HTMLElement>('box'),
  searchBox = useTemplateRef<HTMLInputElement>('searchBox');
const row = (index: number) => box.value?.querySelector<HTMLElement>('[data-request="' + index + '"]');
watch(landing, () => row(selected.value)?.focus());
watch(finding, () => void nextTick(() => searchBox.value?.focus()));
// The name to go back to when a change of name is given up.
let before = '';
watch(
  editing,
  async (index) => {
    if (index < 0) return;
    before = project.value.requests[index]!.name;
    await nextTick();
    const input = box.value?.querySelector<HTMLInputElement>('.rename');
    input?.scrollIntoView?.({ block: 'nearest' });
    input?.focus();
    input?.select();
  },
  { immediate: true },
);
function named(index: number, keep = true) {
  if (editing.value !== index) return;
  if (!keep) project.value.requests[index]!.name = before;
  editing.value = -1;
  void nextTick(() => {
    if (document.activeElement === document.body) row(index)?.focus();
  });
}
function endSearch() {
  query.value = '';
  searching.value = false;
  void nextTick(() => row(selected.value)?.focus());
}
const dragging = shallowRef<TreeRow>(),
  over = shallowRef('');
function release(target: TreeRow) {
  const source = dragging.value;
  dragging.value = undefined;
  over.value = '';
  drop(source, target);
}
function rowKeys(event: KeyboardEvent, row: TreeRow) {
  const current = event.currentTarget as HTMLElement;
  const button = [...current.parentElement!.querySelectorAll<HTMLButtonElement>('[data-tree]')];
  const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
  if (event.key === 'F2') {
    if (row.index >= 0) {
      choose(row.index);
      edit();
    } else folderDialog(row);
  } else if ((event.ctrlKey || event.metaKey) && event.key === 'd' && row.index >= 0) duplicate(row.index);
  else if (step && event.altKey && row.index >= 0) {
    choose(row.index);
    move(step);
  } else if (step) button[button.indexOf(current as HTMLButtonElement) + step]?.focus();
  else if (event.key === 'ArrowLeft' && row.index < 0) hidden.value.add(row.path);
  else if (event.key === 'ArrowRight' && row.index < 0) hidden.value.delete(row.path);
  else return;
  event.preventDefault();
}
const rowMenu = useTemplateRef<InstanceType<typeof ContextMenu>>('rowMenu');
function treeMenu(event: MouseEvent, row: TreeRow) {
  const at = row.index,
    last = project.value.requests.length - 1;
  const chosen = (run: () => void) => () => {
    choose(at);
    if (selected.value === at) run();
  };
  const entries: MenuEntry[] =
    at < 0
      ? [
          { label: 'Rename folder…', icon: 'pen', keys: 'F2', run: () => folderDialog(row) },
          { label: 'New folder…', icon: 'folder', run: () => folderDialog() },
        ]
      : [
          { label: 'Open', icon: 'code', run: () => choose(at) },
          { label: 'Rename…', icon: 'pen', keys: 'F2', divide: true, run: chosen(edit) },
          { label: 'Duplicate', icon: 'copy', keys: label('Mod+D'), run: () => duplicate(at) },
          { label: 'Move up', icon: 'up', disabled: !at, run: chosen(() => move(-1)) },
          { label: 'Move down', icon: 'down', disabled: at === last, run: chosen(() => move(1)) },
          { label: 'Remove', icon: 'trash', divide: true, disabled: !last, run: chosen(removeRequest) },
        ];
  void rowMenu.value?.show(event, entries);
}
</script>
<template>
  <aside
    ref="box"
    class="rail"
    :class="{ shown: sidebar, closed: !list }"
    :style="{ '--width': width + 'px' }"
    aria-label="Request list"
    @keydown.esc.stop="sidebar = false"
  >
    <div class="line top">
      <strong class="grow">Requests</strong>
      <button class="btn quiet" type="button" title="New folder" aria-label="New folder" @click="folderDialog()">
        <AppIcon name="folder" :size="18" />
      </button>
      <button class="btn quiet" type="button" title="Add request" aria-label="Add request" @click="addRequest">
        <AppIcon name="plus" :size="18" />
      </button>
      <button class="btn quiet narrow" type="button" title="Close list" aria-label="Close list" @click="sidebar = false">
        <AppIcon name="close" :size="18" />
      </button>
    </div>
    <input
      v-if="searching"
      ref="searchBox"
      type="search"
      class="input search"
      v-model="query"
      aria-label="Search requests"
      placeholder="Find requests"
      @keydown.esc.stop="endSearch"
    />
    <div class="rows">
      <p v-if="!groups.length" class="hint" role="status">No matching requests.</p>
      <template v-for="row in groups" :key="row.path">
        <button
          type="button"
          class="branch"
          v-if="row.index < 0"
          title="Press F2 or double-click to rename"
          data-tree
          :class="{ over: dragging && over === row.path && dragging.path !== row.path }"
          draggable="true"
          @dragstart="dragging = row"
          @dragend="
            dragging = undefined;
            over = '';
          "
          @dragover.prevent="over = row.path"
          @drop.prevent="release(row)"
          @dblclick="folderDialog(row)"
          @contextmenu="treeMenu($event, row)"
          @keydown="rowKeys($event, row)"
          :aria-expanded="!hidden.has(row.path)"
          :style="{ paddingLeft: 8 + Math.min(8, row.depth) * 12 + 'px' }"
          @click="hidden.has(row.path) ? hidden.delete(row.path) : hidden.add(row.path)"
        >
          <AppIcon :name="hidden.has(row.path) ? 'chevron' : 'chevron-down'" :size="14" /><AppIcon
            name="folder"
            :size="16"
          /><span class="clip">{{ row.name }}</span
          ><span class="count">{{ row.count }}</span>
        </button>
        <input
          v-else-if="editing === row.index"
          v-model="project.requests[row.index]!.name"
          class="input rename"
          aria-label="Request name"
          autocomplete="off"
          @keydown.enter.stop.prevent="named(row.index)"
          @keydown.esc.stop.prevent="named(row.index, false)"
          @blur="named(row.index)"
        />
        <button
          type="button"
          v-else
          class="branch"
          :title="row.name + ' · F2 to rename · ' + label('Mod+D') + ' to duplicate'"
          data-tree
          :class="{ over: dragging && over === row.path && dragging.path !== row.path }"
          :data-request="row.index"
          draggable="true"
          @dragstart="dragging = row"
          @dragend="
            dragging = undefined;
            over = '';
          "
          @dragover.prevent="over = row.path"
          @drop.prevent="release(row)"
          @dblclick="edit"
          @contextmenu="treeMenu($event, row)"
          @keydown="rowKeys($event, row)"
          :aria-pressed="selected === row.index"
          :style="{ paddingLeft: 8 + Math.min(8, row.depth) * 12 + 'px' }"
          @click="choose(row.index)"
        >
          <b :data-method="project.requests[row.index]?.method">{{ project.requests[row.index]?.method }}</b><span class="clip">{{
            row.name || 'Untitled'
          }}</span>
        </button>
      </template>
    </div>
    <ContextMenu ref="rowMenu" label="Request" />
    <SplitLine v-model="width" class="edge" label="List width" :least="180" :most="420" :start="236" :step="16" />
  </aside>
</template>
<style scoped src="./parts.css"></style>
<style scoped>
.rail {
  position: relative;
  display: flex;
  flex: 0 0 min(var(--width), 40%);
  flex-direction: column;
  min-width: 0;
  background: color-mix(in srgb, var(--sunken), var(--panel) 62%);
}
.rail.closed {
  display: none;
}
.edge {
  position: absolute;
  inset: 0 0 0 auto;
}
.top {
  flex: none;
  flex-wrap: nowrap;
  gap: 0;
  padding: 8px 8px 4px 16px;
}
.top .btn {
  padding: 0 7px;
}
.rows {
  flex: 1;
  min-height: 0;
  padding: 0 8px 8px;
  overflow: auto;
}
.search {
  flex: none;
  width: auto;
  margin: 0 8px 8px;
}
.rename {
  width: 100%;
  height: 32px;
  padding: 4px 8px;
}
.over {
  outline: 2px dashed var(--api-accent);
  outline-offset: -2px;
}
.branch b {
  flex: none;
  min-width: 48px;
  font-size: 12px;
  font-weight: 600;
}
.hint {
  padding: 4px 8px;
}
@media (max-width: 959px) {
  .rail,
  .rail.closed {
    display: none;
  }
  .rail.shown {
    display: flex;
    position: absolute;
    z-index: 5;
    inset: 0 auto 0 0;
    width: min(300px, 100%);
    background: var(--panel);
    box-shadow: var(--shadow-2);
  }
}
</style>
