<script setup lang="ts">
import { nextTick, shallowRef, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import type { MenuEntry } from '@/components/work/action';
import { label } from '@/lib/shortcuts';
import AreaList from './AreaList.vue';
import { useSession } from './session';
import { canRelocate, treeRows, type TreeRow } from './tree';
/** The requests of the project in their folders. */
const {
  project,
  selected,
  groups,
  hidden,
  query,
  editing,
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
const area = useTemplateRef<InstanceType<typeof AreaList>>('area');
const row = (index: number) => area.value?.box?.querySelector<HTMLElement>('[data-request="' + index + '"]');
watch(landing, () => row(selected.value)?.focus());
watch(finding, () => void nextTick(() => area.value?.focus()));
// The name to go back to when a change of name is given up.
let before = '';
watch(
  editing,
  async (index) => {
    if (index < 0) return;
    before = project.value.requests[index]!.name;
    await nextTick();
    const input = area.value?.box?.querySelector<HTMLInputElement>('.rename');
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
  if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) treeMenu(event, row);
  else if (event.key === 'F2') {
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
/** The way to a folder without dragging: every folder of the project, and out of all of them. */
function folderMenu(source: TreeRow): MenuEntry {
  const own = source.index < 0 ? source.parts.slice(0, -1) : source.parts;
  const top: TreeRow = { index: -1, depth: 0, path: '[]', parts: [], name: '', count: 0 };
  // A search or a closed folder must not hide a place to go.
  const places = [top, ...treeRows(project.value, new Set(), '').filter((r) => r.index < 0)];
  return {
    label: 'Move to folder',
    icon: 'folder',
    items: places.map((place, i) => {
      const here = place.path === JSON.stringify(own);
      return {
        label: place.parts.join(' / ') || 'Top level',
        ...(here ? { checked: true } : {}),
        divide: i === 1,
        disabled: here || (source.index < 0 && !canRelocate(project.value, source.parts, [...place.parts, source.name])),
        run: () => void moveInto(source, place),
      };
    }),
  };
}
async function moveInto(source: TreeRow, place: TreeRow) {
  drop(source, place);
  await nextTick();
  // The row stands somewhere else now, and the keyboard goes with it.
  const path = source.index < 0 ? JSON.stringify([...place.parts, source.name]) : source.path;
  const at = groups.value.findIndex((r) => r.path === path);
  area.value?.box?.querySelectorAll<HTMLElement>('[data-tree]')[at]?.focus();
}
const rowMenu = useTemplateRef<InstanceType<typeof ContextMenu>>('rowMenu');
function treeMenu(event: MouseEvent | KeyboardEvent, row: TreeRow) {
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
          folderMenu(row),
          { label: 'New folder…', icon: 'plus', divide: true, run: () => folderDialog() },
        ]
      : [
          { label: 'Open', icon: 'code', run: () => choose(at) },
          { label: 'Rename…', icon: 'pen', keys: 'F2', divide: true, run: chosen(edit) },
          { label: 'Duplicate', icon: 'copy', keys: label('Mod+D'), run: () => duplicate(at) },
          { ...folderMenu(row), divide: true },
          { label: 'Move up', icon: 'up', keys: label('Alt+↑'), disabled: !at, run: chosen(() => move(-1)) },
          { label: 'Move down', icon: 'down', keys: label('Alt+↓'), disabled: at === last, run: chosen(() => move(1)) },
          { label: 'Remove', icon: 'trash', divide: true, disabled: !last, run: chosen(removeRequest) },
        ];
  void rowMenu.value?.show(event, entries);
}
</script>
<template>
  <AreaList
    ref="area"
    v-model:query="query"
    title="Requests"
    label="Request list"
    search="Search requests"
    add="New request"
    empty="No requests yet"
    :total="project.requests.length"
    :found="groups.length"
    :chosen="selected"
    @add="addRequest"
  >
    <template #actions>
      <button class="btn quiet" type="button" title="New folder" aria-label="New folder" @click="folderDialog()">
        <AppIcon name="folder" :size="18" />
      </button>
    </template>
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
        <AppIcon :name="hidden.has(row.path) ? 'chevron' : 'chevron-down'" :size="14" /><AppIcon name="folder" :size="16" /><span
          class="clip"
          >{{ row.name }}</span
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
  </AreaList>
  <ContextMenu ref="rowMenu" label="Request" />
</template>
<style scoped>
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
</style>
