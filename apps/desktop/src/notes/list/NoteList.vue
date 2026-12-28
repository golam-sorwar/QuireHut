<script setup lang="ts">
import { useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import NoticeLine from '@/components/work/NoticeLine.vue';
import { nameOf, type NoteList } from '../notebook';
import { today } from '../board/tasks';
import { relative } from '../organize';
import type { Notes } from './notes';
/** The notes of the chosen folder, tag or search. */
const props = defineProps<{ of: Notes; current?: string; busy: boolean }>();
const emit = defineEmits<{ open: [id: string]; menu: [event: MouseEvent, item: NoteList['notes'][number]] }>();
const { query, filter, tag, folder, count, shown, finding, searchError, searchMessage, searches, writingSearch, times, find } =
  props.of;
const list = useTemplateRef<HTMLElement>('list');
watch([query, filter, tag, folder], () => {
  count.value = 80;
  list.value?.scrollTo(0, 0);
});
/** Puts the keyboard on the open note, or on the first one. */
function focus() {
  const box = list.value?.querySelector<HTMLButtonElement>('button[aria-current=true]') ?? list.value?.querySelector('button');
  box?.focus();
  return !!box;
}
defineExpose({ focus });
</script>
<template>
  <section class="inbox" aria-label="Note list">
    <h2 class="row" v-if="query || tag || folder || filter !== 'All'">
      <button
        type="button"
        class="btn quiet"
        v-if="query.trim()"
        :disabled="writingSearch || searches.includes(query.trim())"
        @click="of.saveSearch"
      >
        Save search
      </button>
      <span class="clip grow">{{ folder || tag || filter }}</span><span class="hint muted" role="status">{{
        finding ? 'Searching…' : shown.length
      }}</span>
    </h2>
    <p v-if="searchMessage" class="hint" role="status">{{ searchMessage }}</p>
    <NoticeLine v-if="searchError" tone="failed" :message="searchError" :action="{ label: 'Search again', run: find }" />
    <div ref="list" class="scroll" aria-label="Notes">
      <button
        v-for="item in shown.slice(0, count)"
        :key="item.id"
        class="entry"
        :aria-label="nameOf(item)"
        :aria-current="current === item.id"
        :aria-description="[item.pinned ? 'Pinned' : '', times.get(item.id), item.text].filter(Boolean).join('. ')"
        :disabled="busy"
        @click="emit('open', item.id)"
        @contextmenu="emit('menu', $event, item)"
      >
        <strong class="row"
          ><AppIcon v-if="item.pinned" name="pin" :size="14" /><span class="clip">{{ nameOf(item) }}</span></strong
        >
        <span class="clip">{{ item.text || 'Empty note' }}</span>
        <span class="row when"
          ><time class="muted">{{ relative(today(new Date(item.modified))) }}</time
          ><span class="alarm clip" v-if="times.get(item.id)"
            ><AppIcon name="history" :size="14" /> {{ times.get(item.id) }}</span
          ></span
        >
      </button>
      <button v-if="shown.length > count" class="btn wide" @click="count += 80">Show more notes</button>
      <p v-if="!shown.length && !finding && !searchError" class="muted">
        {{
          query
            ? 'No matches. Try another word.'
            : filter === 'All' && !tag
              ? 'Choose New note to start writing.'
              : 'No notes here.'
        }}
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
.inbox h2 {
  min-height: 56px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--line);
}
.inbox .scroll {
  padding: 8px;
}
.inbox p {
  padding: 8px;
}
.entry {
  display: grid;
  width: 100%;
  padding: 12px;
  text-align: left;
  gap: 4px;
  border-radius: var(--r);
  font-size: 13px;
  grid-template-columns: minmax(0, 1fr);
}
.entry .clip:not(.alarm) {
  font-size: 14px;
}
.entry strong {
  font-size: 14px;
}
.entry + .entry {
  margin-top: 4px;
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
