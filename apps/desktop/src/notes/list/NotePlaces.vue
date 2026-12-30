<script setup lang="ts">
import { computed, ref, useTemplateRef, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { taskList } from '../reminders/lists';
import { smart, type Notes } from './notes';
import { searchRule } from './search';
/** Folders, tags and saved searches beside the list. */
const props = defineProps<{ of: Notes }>();
const emit = defineEmits<{ chosen: []; searched: [] }>();
const { tags, tree, folder, tag, filter, searches, notebookKey, writingSearch, query, countFor, updateSearches } = props.of;
const box = useTemplateRef<HTMLElement>('box');
const places = [
  { label: 'All', icon: 'book' },
  { label: 'To sort', icon: 'note' },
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
// A named rule uses the same per-notebook store as any other deliberately saved search.
const saved = computed(() =>
  searches.value
    .filter((raw) => !taskList(raw))
    .map((raw) => {
      const match = /^collection:"([^"]{1,80})" (.+)$/.exec(raw);
      return { raw, name: match?.[1], rule: match?.[2] ?? raw };
    }),
);
const folders = computed(() => saved.value.filter((s) => s.name));
const plain = computed(() => saved.value.filter((s) => !s.name));
const adding = ref(false),
  name = ref(''),
  rule = ref('');
const entry = computed(() => `collection:"${name.value.trim()}" ${rule.value.trim()}`);
const issue = computed(() => {
  if (name.value.includes('"')) return 'Choose a name without quotation marks.';
  if (folders.value.some((f) => f.name?.toLowerCase() === name.value.trim().toLowerCase()))
    return 'Choose a different folder name.';
  if (entry.value.length > 512) return 'Use a shorter name or rule.';
  return searchRule(rule.value).error;
});
function create() {
  name.value = '';
  rule.value = query.value;
  adding.value = true;
}
async function keep() {
  if (!name.value.trim() || !rule.value.trim() || issue.value || writingSearch.value) return;
  const item = entry.value;
  await updateSearches([...searches.value, item]);
  if (searches.value.includes(item)) adding.value = false;
}
watch(notebookKey, () => (adding.value = false));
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
    <h3 class="muted row">
      <span class="grow">Smart folders</span
      ><button type="button" class="icon-btn" title="New smart folder" aria-label="New smart folder" @click="create">
        <AppIcon name="plus" :size="16" />
      </button>
    </h3>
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
    <div v-for="item in folders" :key="item.raw" class="row saved">
      <button
        type="button"
        class="clip grow"
        :title="item.rule"
        :aria-pressed="query === item.rule && filter === 'All' && !tag && !folder"
        @click="search(item.rule)"
      >
        {{ item.name }}
      </button>
      <button
        type="button"
        class="icon-btn"
        :aria-label="'Remove smart folder ' + item.name"
        :disabled="writingSearch"
        @click="updateSearches(searches.filter((q) => q !== item.raw))"
      >
        <AppIcon name="close" :size="14" />
      </button>
    </div>
    <h3 v-if="tags.length" class="muted">Tags</h3>
    <button
      v-for="item in tags"
      :key="item.path"
      class="row"
      :title="'Tag: ' + item.path"
      :aria-label="item.path"
      :aria-description="`Tag · ${item.count} notes`"
      :aria-current="tag === item.path"
      :style="{ paddingLeft: 8 + Math.min(item.depth, 5) * 16 + 'px' }"
      @click="choose('All', item.path)"
    >
      <AppIcon name="tag" :size="17" /><span class="clip grow">{{ item.name }}</span
      ><span>{{ item.count }}</span>
    </button>
    <h3 v-if="plain.length" class="muted">Saved searches{{ notebookKey ? '' : ' · this session' }}</h3>
    <div class="row saved" v-for="{ raw: q } in plain" :key="q">
      <button class="clip grow" :aria-label="'Search for ' + q" @click="search(q)">{{ q }}</button><button
        class="icon-btn"
        :aria-label="'Remove saved search for ' + q"
        :disabled="writingSearch"
        @click="updateSearches(searches.filter((item) => item !== q))"
      >
        <AppIcon name="close" :size="14" />
      </button>
    </div>
    <ModalDialog v-if="adding" title="New smart folder" @close="!writingSearch && (adding = false)">
      <form class="stack" @submit.prevent="keep">
        <label>Name<input v-model="name" autofocus required class="input" aria-label="Smart folder name" maxlength="80" /></label>
        <label
          >Search rule<input
            v-model="rule"
            required
            class="input"
            aria-label="Search rule"
            maxlength="512"
            placeholder="tag:school has:task"
        /></label>
        <p class="muted">
          Combine a phrase with filters like tag:school, folder:"Next term", title:lesson, is:pinned, is:daily, is:unfiled,
          has:task, has:picture or has:link. Filter by last change with before:2026-06-01 or after:2026-01-01.
        </p>
        <p v-if="!notebookKey">This folder will last for this session only.</p>
        <p v-if="issue || of.searchMessage.value" role="alert">{{ issue || of.searchMessage.value }}</p>
        <div class="actions">
          <button type="button" class="btn" :disabled="writingSearch" @click="adding = false">Cancel</button>
          <button type="submit" class="btn primary" :disabled="writingSearch || !name.trim() || !rule.trim() || !!issue">
            Save smart folder
          </button>
        </div>
      </form>
    </ModalDialog>
  </nav>
</template>
<style scoped>
nav {
  padding: 16px 12px 12px;
}
nav > button,
.saved button {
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
nav > button:hover,
.saved button:hover {
  background: var(--sunken);
}
[aria-current='true'],
.saved [aria-pressed='true'] {
  background: var(--warn-tint);
  color: var(--warn);
  font-weight: 600;
}
</style>
