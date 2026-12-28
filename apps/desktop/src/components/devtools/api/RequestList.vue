<script setup lang="ts">
import { nextTick, shallowRef, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';
import type { MenuEntry } from '@/components/work/action';
import { native } from '@/lib/bridge';
import { label } from '@/lib/shortcuts';
import { mock } from './mock';
import { useSession } from './session';
import type { TreeRow } from './tree';
/** The requests of the project in their folders, and the way to its other parts. */
const {
  area,
  project,
  selected,
  request,
  folder,
  groups,
  hidden,
  query,
  searching,
  editing,
  sidebar,
  naming,
  finding,
  choose,
  move,
  addRequest,
  removeRequest,
  duplicate,
  edit,
  setFolder,
  folderDialog,
  drop,
  show,
  livePage,
} = useSession();
const title = useTemplateRef<HTMLInputElement>('title'),
  searchBox = useTemplateRef<HTMLInputElement>('searchBox');
watch(naming, () => void nextTick(() => title.value?.select()));
watch(finding, () => void nextTick(() => searchBox.value?.focus()));
const dragging = shallowRef<TreeRow>();
function release(row: TreeRow) {
  const source = dragging.value;
  dragging.value = undefined;
  drop(source, row);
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
    v-if="area !== 'run'"
    class="rail scroll"
    :class="{ shown: sidebar }"
    aria-label="Request list"
    @keydown.esc.stop="sidebar = false"
  >
    <div class="line">
      <strong class="grow">Requests</strong>
      <button class="btn quiet" type="button" title="New folder" aria-label="New folder" @click="folderDialog()">
        <AppIcon name="folder" :size="15" />
      </button>
      <button class="btn quiet" type="button" title="Add request" aria-label="Add request" @click="addRequest">
        <AppIcon name="plus" :size="16" />
      </button>
      <button class="btn quiet narrow" type="button" aria-label="Close list" @click="sidebar = false">
        <AppIcon name="close" :size="16" />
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
      @keydown.esc.stop="
        query = '';
        searching = false;
      "
    />
    <p v-if="!groups.length" class="hint">No matching requests.</p>
    <ContextMenu ref="rowMenu" label="Request" />
    <template v-for="row in groups" :key="row.path">
      <button
        type="button"
        class="branch"
        v-if="row.index < 0"
        title="Press F2 or double-click to rename"
        data-tree
        draggable="true"
        @dragstart="dragging = row"
        @dragend="dragging = undefined"
        @dragover.prevent
        @drop.prevent="release(row)"
        @dblclick="folderDialog(row)"
        @contextmenu="treeMenu($event, row)"
        @keydown="rowKeys($event, row)"
        :aria-expanded="!hidden.has(row.path)"
        :style="{ paddingLeft: 8 + Math.min(8, row.depth) * 12 + 'px' }"
        @click="hidden.has(row.path) ? hidden.delete(row.path) : hidden.add(row.path)"
      >
        <AppIcon :name="hidden.has(row.path) ? 'chevron' : 'down'" :size="14" /><AppIcon name="folder" :size="16" /><span
          class="clip"
          >{{ row.name }}</span
        ><span class="count">{{ row.count }}</span>
      </button>
      <button
        type="button"
        v-else
        class="branch"
        title="F2 to edit · Ctrl+D to duplicate"
        data-tree
        :data-request="row.index"
        draggable="true"
        @dragstart="dragging = row"
        @dragend="dragging = undefined"
        @dragover.prevent
        @drop.prevent="release(row)"
        @dblclick="edit"
        @contextmenu="treeMenu($event, row)"
        @keydown="rowKeys($event, row)"
        :aria-pressed="selected === row.index && area === 'requests'"
        :style="{ paddingLeft: 8 + Math.min(8, row.depth) * 12 + 'px' }"
        @click="choose(row.index)"
      >
        <b :data-method="project.requests[row.index]?.method">{{ project.requests[row.index]?.method }}</b><span class="clip">{{
          row.name || 'Untitled'
        }}</span>
      </button>
    </template>
    <button type="button" class="btn quiet detail-toggle" :aria-expanded="editing" @click="editing = !editing">
      <AppIcon name="pen" :size="14" />Request details
    </button>
    <section class="details" v-show="editing">
      <label
        >Request name<input ref="title" v-model="request.name" class="input" aria-label="Request name" autocomplete="off"
      /></label>
      <label
        >Description<input v-model="request.description" class="input" aria-label="Request description" autocomplete="off"
      /></label>
      <label
        >Folder path<input
          :value="folder.join(' / ')"
          class="input"
          aria-label="Folder path"
          placeholder="Users / New"
          autocomplete="off"
          @change="setFolder"
      /></label>
      <div class="line">
        <button class="btn quiet" type="button" title="Duplicate request" aria-label="Duplicate request" @click="duplicate()">
          <AppIcon name="copy" :size="16" />
        </button>
        <button
          class="btn quiet"
          type="button"
          title="Move up"
          aria-label="Move request up"
          :disabled="!selected"
          @click="move(-1)"
        >
          <AppIcon name="up" :size="16" />
        </button>
        <button
          class="btn quiet"
          type="button"
          title="Move down"
          aria-label="Move request down"
          :disabled="selected === project.requests.length - 1"
          @click="move(1)"
        >
          <AppIcon name="down" :size="16" />
        </button>
        <button
          class="btn quiet"
          type="button"
          title="Remove request"
          aria-label="Remove request"
          :disabled="project.requests.length < 2"
          @click="removeRequest"
        >
          <AppIcon name="trash" :size="16" />
        </button>
      </div>
    </section>
    <button type="button" class="branch heading" @click="show('samples')">
      <AppIcon name="table" :size="16" />Sample data<span class="count">{{ project.samples.tables.length }}</span>
    </button>
    <button v-for="(t, i) of project.samples.tables" :key="i" type="button" class="branch" @click="show('samples')">
      <AppIcon name="table" :size="15" /><span class="clip">{{ t.name }}</span
      ><span class="count">{{ t.rows }}</span>
    </button>
    <strong class="heading">This computer</strong>
    <button type="button" class="branch" @click="show('server')">
      <AppIcon name="desktop" :size="16" />Mock server<span class="count">{{ mock.port || 'Off' }}</span>
    </button>
    <button type="button" class="branch" @click="show('server')">
      Routes<span class="count">{{ project.routes.length }}</span>
    </button>
    <button v-if="native && area !== 'live'" type="button" class="branch" @click="livePage(true)">
      <AppIcon name="history" :size="16" />Webhook inbox
    </button>
  </aside>
</template>
<style scoped src="./parts.css"></style>
<style scoped>
.rail {
  flex: 0 0 236px;
  width: 236px;
  background: color-mix(in srgb, var(--sunken), var(--panel) 62%);
  border-right: 1px solid var(--line);
  padding: 10px 8px;
  min-width: 0;
}
.rail > .line {
  padding: 0 4px 0 8px;
  gap: 2px;
  color: var(--muted);
  font-size: 12px;
}
.rail .btn {
  padding: 4px 6px;
}
.branch,
.heading {
  display: flex;
  align-items: center;
  gap: 8px;
  text-align: left;
  width: 100%;
  min-height: 32px;
  border: 0;
  border-radius: 8px;
  padding: 4px 8px;
  color: var(--ink);
  background: none;
  line-height: 20px;
  cursor: pointer;
}
.branch:hover {
  background: var(--sunken);
}
.branch[aria-pressed='true'] {
  background: var(--api-soft);
  color: var(--api-ink);
  font-weight: 600;
}
.branch svg {
  flex: none;
}
.branch b {
  font-weight: 600;
  font-size: 11px;
  min-width: 48px;
}
.heading {
  font-size: 12px;
  font-weight: 600;
  color: var(--muted);
  margin-top: 16px;
}
strong.heading {
  cursor: default;
}
.detail-toggle {
  color: var(--muted);
  margin-top: 4px;
}
.search {
  width: 100%;
  margin-bottom: 6px;
}
.details {
  display: grid;
  gap: 6px;
  padding: 4px;
}
.details label {
  display: grid;
  font-size: 12px;
  color: var(--muted);
  gap: 4px;
  min-width: 0;
}
.details .input {
  width: 100%;
  color: var(--ink);
}
@media (max-width: 959px) {
  .rail {
    display: none;
  }
  .rail.shown {
    display: block;
    position: absolute;
    z-index: 5;
    inset: 0 auto 0 0;
    box-shadow: var(--shadow-2);
    background: var(--panel);
  }
}
</style>
