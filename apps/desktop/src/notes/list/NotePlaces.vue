<script setup lang="ts">
import { useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { smart, type Notes } from './notes';
/** Folders, tags and saved searches beside the list. */
const props = defineProps<{ of: Notes }>();
const emit = defineEmits<{ chosen: []; searched: [] }>();
const { groups, tree, folder, tag, filter, searches, notebookKey, writingSearch, query, countFor, updateSearches } = props.of;
const box = useTemplateRef<HTMLElement>('box');
const places = [
  { label: 'All', icon: 'book' },
  { label: 'Pinned', icon: 'pin' },
  { label: 'Due', icon: 'bell' },
  { label: 'Done', icon: 'check' },
  { label: 'Deleted', icon: 'trash' },
] as const;
function choose(label: string, selectedTag = '', selectedFolder = '') {
  props.of.choose(label, selectedTag, selectedFolder);
  emit('chosen');
}
function search(text: string) {
  props.of.reset();
  query.value = text;
  emit('searched');
}
defineExpose({ focus: () => box.value?.querySelector<HTMLButtonElement>('button[aria-current="true"]')?.focus() });
</script>
<template>
  <nav ref="box" class="scroll" aria-label="Browse notes">
    <button
      v-for="group in places"
      :key="group.label"
      class="row"
      :aria-label="group.label"
      :aria-current="!folder && !tag && filter === group.label"
      @click="choose(group.label)"
    >
      <AppIcon :name="group.icon" :size="17" /><span class="clip grow">{{
        group.label === 'All' ? 'All notes' : group.label
      }}</span
      ><span>{{ countFor(group.label) }}</span>
    </button>
    <h3 class="muted">Folders</h3>
    <button
      v-for="item of tree"
      :key="item.path"
      class="row"
      :title="item.path"
      :aria-label="item.path"
      :aria-current="folder === item.path"
      :style="{ paddingLeft: 8 + Math.min(item.depth, 5) * 16 + 'px' }"
      @click="choose('All', '', item.path)"
    >
      <AppIcon name="folder" :size="17" /><span class="clip grow">{{ item.name }}</span
      ><span>{{ item.count }}</span>
    </button>
    <button class="row" :aria-current="filter === 'Daily pages'" @click="choose('Daily pages')">
      <AppIcon name="folder" :size="17" /><span class="clip grow">Daily pages</span><span>{{ countFor('Daily pages') }}</span>
    </button>
    <h3 class="muted">Smart folders</h3>
    <button
      v-for="name in smart"
      :key="name"
      class="row"
      :title="name === 'This week' ? 'Changed in the last 7 days' : undefined"
      :aria-current="!folder && !tag && filter === name"
      @click="choose(name)"
    >
      <AppIcon :name="name === 'Pictures' ? 'image' : name === 'Open tasks' ? 'checklist' : 'history'" :size="17" /><span
        class="clip grow"
        >{{ name }}</span
      ><span>{{ countFor(name) }}</span>
    </button>
    <h3 v-if="groups.tags.size" class="muted">Tags</h3>
    <button
      v-for="[item, total] in groups.tags"
      :key="item"
      class="row"
      :aria-label="item"
      :aria-current="tag === item"
      @click="choose('All', item)"
    >
      <AppIcon name="tag" :size="17" /><span class="clip grow">{{ item }}</span
      ><span>{{ total }}</span>
    </button>
    <h3 v-if="searches.length" class="muted">Saved searches{{ notebookKey ? '' : ' · this session' }}</h3>
    <div class="row saved" v-for="(q, i) in searches" :key="q">
      <button class="clip grow" :aria-label="'Search for ' + q" @click="search(q)">{{ q }}</button><button
        class="icon-btn"
        :aria-label="'Remove saved search for ' + q"
        :disabled="writingSearch"
        @click="updateSearches(searches.filter((_, index) => index !== i))"
      >
        <AppIcon name="close" :size="14" />
      </button>
    </div>
  </nav>
</template>
<style scoped>
nav {
  padding: 16px 12px 12px;
}
nav button {
  width: 100%;
  padding: 8px;
  border-radius: var(--r-s);
  font-size: 13px;
  text-align: left;
}
.saved button {
  width: auto;
}
nav h3 {
  margin: 16px 8px 4px;
  font-size: 13px;
}
nav button:hover {
  background: var(--sunken);
}
[aria-current='true'] {
  background: var(--warn-tint);
  color: var(--warn);
  font-weight: 600;
}
</style>
