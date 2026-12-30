<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { clearedHistory, settings } from '@/lib/store';
import type { Notes } from '../list/notes';
import { listPrefix, taskList } from './lists';

const props = defineProps<{ of?: Notes }>();
const folder = defineModel<string>('folder', { required: true }),
  tag = defineModel<string>('tag', { required: true }),
  priority = defineModel<string>('priority', { required: true });
const open = ref(false),
  name = ref(''),
  temporary = ref<string[]>([]);
const book = computed(() => props.of?.notebookKey.value);
const keep = computed(() => !!book.value && settings.keepRecents);
const writing = computed(() => keep.value && props.of?.writingSearch.value);
const entries = computed(() => (keep.value ? props.of!.searches.value : temporary.value));
const lists = computed(() => entries.value.map(taskList).filter((list) => !!list));
const current = computed(() => ({ folder: folder.value, tag: tag.value, priority: priority.value }));
type Filters = typeof current.value;
function describe({ folder, tag, priority }: Filters) {
  return [folder && 'Folder: ' + folder, tag && 'Tag: ' + tag, priority && 'Priority: ' + priority].filter(Boolean).join(' · ');
}
function close() {
  open.value = false;
  name.value = '';
}
watch([book, () => settings.keepRecents, clearedHistory], () => {
  temporary.value = [];
  close();
});
function apply(list?: Filters) {
  folder.value = list?.folder ?? '';
  tag.value = list?.tag ?? '';
  priority.value = list?.priority ?? '';
  close();
}
const record = computed(() => listPrefix + JSON.stringify([name.value.trim(), folder.value, tag.value, priority.value]));
const issue = computed(() => {
  if (entries.value.length >= 64) return 'Remove a list or saved search before adding another.';
  if (!name.value.trim()) return '';
  if (lists.value.some((list) => list.name.toLowerCase() === name.value.trim().toLowerCase())) return 'Choose a different name.';
  if (!taskList(record.value)) return 'Use a shorter name or simpler filters.';
  return '';
});
async function update(next: string[]) {
  if (writing.value) return;
  if (keep.value) await props.of!.updateSearches(next);
  else temporary.value = next;
}
async function save() {
  if (!name.value.trim() || !describe(current.value) || issue.value || writing.value) return;
  const raw = record.value;
  await update([...entries.value, raw]);
  if (entries.value.includes(raw)) close();
}
</script>
<template>
  <button type="button" class="btn quiet" aria-label="Smart lists" @click="open = true">
    <AppIcon name="checklist" :size="18" />Smart lists
  </button>
  <Teleport to="body">
    <ModalDialog v-if="open" title="Smart lists" @close="!writing && close()">
      <form class="stack lists" @submit.prevent="save">
        <div v-if="lists.length" class="scroll">
          <div v-for="list in lists" :key="list.raw" class="row">
            <button
              type="button"
              class="grow"
              :aria-label="'Apply smart list ' + list.name"
              :disabled="writing"
              @click="apply(list)"
            >
              {{ list.name }}<small class="muted">{{ describe(list) }}</small>
            </button>
            <button
              type="button"
              class="icon-btn"
              :aria-label="'Remove smart list ' + list.name"
              :disabled="writing"
              @click="update(entries.filter((item) => item !== list.raw))"
            >
              <AppIcon name="close" :size="16" />
            </button>
          </div>
        </div>
        <template v-if="folder || tag || priority">
          <p>{{ describe(current) }}</p>
          <label>Name<input v-model="name" class="input" aria-label="Smart list name" autofocus maxlength="80" required /></label>
          <p v-if="issue" role="alert">{{ issue }}</p>
        </template>
        <p v-else>Choose a folder, tag or priority in the toolbar to save a list.</p>
        <p class="muted">
          Search words stay separate.
          {{
            keep
              ? 'Saved lists stay in this notebook’s settings until you remove them.'
              : 'Lists last only until you leave the task views or clear history.'
          }}
        </p>
        <p v-if="keep && of?.searchMessage.value" role="alert">{{ of.searchMessage.value }}</p>
        <div class="actions">
          <button v-if="folder || tag || priority" class="btn quiet" type="button" :disabled="writing" @click="apply()">
            Clear filters
          </button>
          <button class="btn" type="button" :disabled="writing" @click="close">Close</button>
          <button
            v-if="folder || tag || priority"
            class="btn primary"
            type="submit"
            :disabled="writing || !name.trim() || !!issue"
          >
            Save smart list
          </button>
        </div>
      </form>
    </ModalDialog>
  </Teleport>
</template>
<style scoped>
.lists {
  overflow-wrap: anywhere;
}
.scroll {
  max-height: 30vh;
}
.grow {
  min-width: 0;
  padding: var(--gap-2);
  text-align: left;
}
.grow:hover {
  background: var(--tint);
}
small,
.input {
  display: block;
  width: 100%;
}
</style>
