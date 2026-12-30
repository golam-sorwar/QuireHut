<script setup lang="ts">
import { computed, nextTick, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import { idFirst, nameOf, type NoteList } from '../notebook';
import { today } from '../board/tasks';
import { groupOf, orders, relative } from '../organize';
import MarkedText from './MarkedText.vue';
import SmallPicture from './SmallPicture.vue';
import type { Notes } from './notes';
import type { Several } from './several';
/** The notes of the chosen folder, tag or search. */
const props = defineProps<{ of: Notes; several: Several; current?: string; busy: boolean }>();
const emit = defineEmits<{
  open: [id: string];
  menu: [event: MouseEvent | KeyboardEvent, item: NoteList['notes'][number]];
  organize: [tag: boolean];
  share: [];
}>();
const { books, query, filter, tag, folder, count, shown, finding, searchError, searchMessage, searches } = props.of;
const { writingSearch, times, find, order, facts, rule } = props.of;
const { choosing, chosen, ids, pinned, message, undo, start, stop, toggle, all, pin, remove } = props.several;
const list = useTemplateRef<HTMLElement>('list');
watch([query, filter, tag, folder, order], () => {
  count.value = 80;
  list.value?.scrollTo(0, 0);
});
const deleted = computed(() => filter.value === 'Deleted');
const rows = computed(() => {
  let before = '';
  const here = new Set(shown.value.map((n) => n.id));
  return shown.value.slice(0, count.value).map((item) => {
    const group = groupOf(item, order.value),
      head = group !== before ? group : '';
    before = group;
    return {
      item,
      key: here.has(idFirst(item.id)) ? item.id : idFirst(item.id),
      head,
      fact: facts.value[item.id],
      tags: item.tags.filter((t) => !t.startsWith('folder/')).slice(0, 3),
    };
  });
});
const sorting = computed(() =>
  orders.map((label) => ({ label, checked: order.value === label, run: () => (order.value = label) })),
);
function click(e: MouseEvent, id: string) {
  if (!deleted.value && (choosing.value || e.shiftKey || e.ctrlKey || e.metaKey)) toggle(id, e.shiftKey);
  else emit('open', id);
}
/** More rows come by themselves near the end. */
function scrolled() {
  const box = list.value!;
  if (count.value < shown.value.length && box.scrollTop + box.clientHeight * 2 > box.scrollHeight) count.value += 80;
}
/** The menu key and Shift+F10 open the same menu as a right click. */
function menuKey(e: KeyboardEvent, item: NoteList['notes'][number]) {
  if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) emit('menu', e, item);
}
function key(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey;
  if (choosing.value && e.key === 'Escape') {
    stop();
    void nextTick(focus);
  } else if (choosing.value && mod && e.key.toLowerCase() === 'a') all();
  else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    const entries = [...list.value!.querySelectorAll<HTMLElement>('.entry')];
    const at = entries.indexOf(document.activeElement as HTMLElement);
    if (at < 0) return;
    entries[at + (e.key === 'ArrowDown' ? 1 : -1)]?.focus();
  } else return;
  e.preventDefault();
  e.stopPropagation();
}
/** Puts the keyboard on the open note, or on the first one. */
function focus() {
  const box = list.value?.querySelector<HTMLButtonElement>('button[aria-current=true]') ?? list.value?.querySelector('button');
  box?.focus();
  return !!box;
}
defineExpose({ focus });
</script>
<template>
  <section class="inbox" aria-label="Note list" @keydown="key">
    <div v-if="choosing" class="row head choice" role="group" aria-label="Chosen notes">
      <span class="grow" role="status">{{ ids.length }} chosen</span>
      <button type="button" class="btn quiet" @click="all">All</button>
      <button type="button" class="btn quiet" @click="stop">Cancel</button>
      <div class="row doing">
        <button
          v-for="tool in [
            { name: 'Move to a folder', icon: 'folder', run: () => emit('organize', false) },
            { name: 'Add a tag', icon: 'tag', run: () => emit('organize', true) },
            { name: pinned ? 'Unpin' : 'Pin', icon: 'pin', run: pin },
            { name: 'Print or export', icon: 'print', run: () => emit('share') },
            { name: 'Move to Deleted', icon: 'trash', run: remove },
          ] as const"
          :key="tool.icon"
          type="button"
          class="icon-btn"
          :title="tool.name"
          :aria-label="tool.name + ', chosen notes'"
          :disabled="!ids.length || busy"
          @click="tool.run"
        >
          <AppIcon :name="tool.icon" :size="18" />
        </button>
      </div>
    </div>
    <div v-else class="row head">
      <h2 class="clip grow">{{ folder || tag || (filter === 'All' ? (query.trim() ? 'Search' : 'All notes') : filter) }}</h2>
      <span class="hint muted" role="status">{{ finding ? 'Searching…' : shown.length }}</span>
      <button
        type="button"
        class="btn quiet"
        v-if="query.trim()"
        :disabled="writingSearch || !!rule.error || searches.includes(query.trim())"
        @click="of.saveSearch"
      >
        Save search
      </button>
      <DropMenu label="Sort notes" icon="sort-down" :items="sorting" />
      <button
        v-if="!deleted && shown.length"
        type="button"
        class="icon-btn"
        title="Choose several notes"
        aria-label="Choose several notes"
        @click="start()"
      >
        <AppIcon name="checklist" :size="18" />
      </button>
    </div>
    <p v-if="message" class="row told" role="status">
      <span class="grow">{{ message }}</span>
      <button v-if="undo" type="button" class="btn quiet" :disabled="busy" @click="undo()">Undo</button>
      <button type="button" class="icon-btn" aria-label="Dismiss message" @click="message = ''">
        <AppIcon name="close" :size="14" />
      </button>
    </p>
    <p v-if="searchMessage" class="hint" role="status">{{ searchMessage }}</p>
    <p v-if="rule.error" class="hint" role="status">{{ rule.error }}</p>
    <p v-else-if="filter === 'To sort'" class="hint muted">
      Add a tag or choose a folder to file a note. Daily pages stay separate.
    </p>
    <NoticeLine v-if="searchError" tone="failed" :message="searchError" :action="{ label: 'Search again', run: find }" />
    <div ref="list" class="scroll" aria-label="Notes" @scroll.passive="scrolled">
      <template v-for="{ item, key: own, head, fact, tags } in rows" :key="own">
        <h3 v-if="head" class="clip muted">{{ head }}</h3>
        <button
          type="button"
          class="entry"
          :class="{ pictured: fact?.picture }"
          :aria-label="nameOf(item)"
          :aria-current="current === item.id"
          :aria-pressed="choosing ? chosen.has(item.id) : undefined"
          :aria-description="[item.pinned ? 'Pinned' : '', times.get(item.id), item.text].filter(Boolean).join('. ')"
          :disabled="busy"
          @click="click($event, item.id)"
          @contextmenu="emit('menu', $event, item)"
          @keydown="menuKey($event, item)"
        >
          <strong class="row"
            ><span v-if="choosing" class="box"><AppIcon v-if="chosen.has(item.id)" name="check" :size="14" /></span
            ><AppIcon v-if="item.pinned" name="pin" :size="14" /><span class="clip"
              ><MarkedText :text="nameOf(item)" :query="rule.text" /></span
          ></strong>
          <span class="clip line"><MarkedText :text="fact?.hit || item.text || 'Empty note'" :query="rule.text" /></span>
          <span class="row when"
            ><time class="muted">{{ relative(today(new Date(item.modified))) }}</time
            ><span class="alarm clip" v-if="times.get(item.id)"
              ><AppIcon name="history" :size="14" /> {{ times.get(item.id) }}</span
            ><span v-for="name in tags" :key="name" class="chip clip">{{ name }}</span></span
          >
          <SmallPicture v-if="fact?.picture" :of="fact.picture" />
        </button>
      </template>
      <button v-if="shown.length > count" class="btn wide" @click="count += 80">Show more notes</button>
      <p v-if="!shown.length && !finding && !searchError && !rule.error" class="muted">
        {{
          query
            ? 'No matches. Try another word.'
            : filter === 'All' && !tag
              ? 'Choose New note to start writing.'
              : 'No notes here.'
        }}
      </p>
      <p v-if="books?.unread" class="muted hint">
        {{ books.unread === 1 ? '1 file is' : books.unread + ' files are' }} not shown. Each is damaged, too large or a copy of
        another note.
      </p>
    </div>
  </section>
</template>
<style scoped>
.alarm {
  color: var(--warn);
  display: flex;
  align-items: center;
  font-size: 12px;
  gap: 4px;
}
.inbox {
  display: flex;
  min-height: 0;
  min-width: 0;
  flex-direction: column;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
.head {
  min-height: 48px;
  padding: 4px 8px 4px 16px;
  gap: 4px;
  border-bottom: 1px solid var(--line);
}
.choice {
  flex-wrap: wrap;
}
.doing {
  flex-basis: 100%;
  gap: 8px;
}
h2 {
  font-size: 14px;
}
h3 {
  margin: 12px 12px 4px;
  font-size: 12px;
}
h3:first-child {
  margin-top: 4px;
}
.box {
  display: grid;
  place-items: center;
  flex: none;
  width: 18px;
  height: 18px;
  border: 1px solid var(--muted);
  border-radius: 4px;
}
.entry[aria-pressed='true'] {
  background: var(--sunken);
}
.entry[aria-pressed='true'] .box {
  color: #fff;
  background: var(--action);
  border-color: var(--action);
}
.told {
  border-bottom: 1px solid var(--line);
  font-size: 13px;
}
.chip {
  padding: 0 8px;
  font-size: 12px;
  color: var(--muted);
  background: var(--sunken);
  border-radius: 6px;
}
.pictured {
  grid-template-columns: minmax(0, 1fr) 48px;
  column-gap: 12px;
}
.pictured > :not(.small-picture) {
  grid-column: 1;
}
.small-picture {
  grid-column: 2;
  grid-row: 1 / span 3;
  align-self: center;
}
.inbox .scroll {
  padding: 8px;
}
.inbox p {
  padding: 8px;
}
.entry {
  display: grid;
  content-visibility: auto;
  contain-intrinsic-height: auto 86px;
  width: 100%;
  padding: 12px;
  text-align: left;
  gap: 4px;
  border-radius: var(--r);
  font-size: 13px;
  grid-template-columns: minmax(0, 1fr);
}
.entry .line {
  font-size: 14px;
}
.entry strong {
  font-size: 14px;
}
.entry + .entry {
  margin-top: 2px;
}
time {
  font-size: 12px;
}
.entry:hover {
  background: var(--sunken);
}
.entry[aria-current='true'] {
  background: var(--warn-tint);
  color: var(--ink);
}
</style>
