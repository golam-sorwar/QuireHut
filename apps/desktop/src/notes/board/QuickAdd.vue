<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { plainDate } from '../plainDate';
import { relative } from '../organize';
import { upcomingDates } from '../reminders/schedule';
import { custom, repeatName, taskDates } from './repeats';
import { blank, taskLine, taskTags, type Entry } from './tasks';
/** One line for a task. What was understood is shown before anything is saved. */
const props = defineProps<{ busy: boolean; add: (entry: Entry, remind: boolean) => Promise<boolean> }>();
const emit = defineEmits<{ details: [entry: Entry, remind: boolean] }>();
const text = ref(''),
  words = ref(false),
  remind = ref(true),
  issue = ref('');
const found = computed(() => plainDate(text.value));
const understood = computed(
  () => !words.value && (!!found.value.date || !!found.value.priority || found.value.repeat !== 'once'),
);
const entry = computed<Entry>(() => ({ ...blank(), ...(understood.value ? found.value : { title: text.value.trim() }) }));
const tags = computed(() => [...new Set(taskTags(entry.value.title))].join(', '));
const zone = computed(() => (entry.value.time ? Intl.DateTimeFormat().resolvedOptions().timeZone : ''));
const upcoming = computed(() => {
  const { date, time, repeat, anchor } = entry.value;
  if (!date || repeat === 'once') return [];
  if (custom(entry.value) || anchor) return taskDates(entry.value);
  return upcomingDates({
    date,
    time: time || null,
    repeat,
    zone: zone.value || Intl.DateTimeFormat().resolvedOptions().timeZone,
  });
});
const day = computed(() => {
  if (!entry.value.date) return '';
  const name = relative(entry.value.date),
    long = new Date(entry.value.date).toLocaleDateString(undefined, {
      timeZone: 'UTC',
      weekday: 'short',
      day: 'numeric',
      month: 'short',
    });
  return /^(Today|Tomorrow)$/.test(name) ? name + ', ' + long : long;
});
function clear() {
  text.value = issue.value = '';
  words.value = false;
  remind.value = true;
}
async function submit() {
  if (!entry.value.title || props.busy) return;
  issue.value = '';
  try {
    taskLine(entry.value);
    if (await props.add(entry.value, remind.value && !!entry.value.time)) clear();
  } catch (e) {
    issue.value = e instanceof Error ? e.message : 'Check the task and try again.';
  }
}
function details() {
  emit('details', entry.value, remind.value && !!entry.value.time);
  clear();
}
</script>
<template>
  <div class="quick-add" role="group" aria-label="New task in one line">
    <div class="row">
      <AppIcon name="plus" :size="16" />
      <input
        v-model="text"
        class="grow"
        type="text"
        maxlength="600"
        aria-label="Add a task in one line"
        placeholder="Add a task, such as Call Aoife #work tomorrow at 3, every week"
        aria-describedby="quick-add-found"
        @keydown.esc="clear"
        @keydown.enter.prevent="!$event.isComposing && submit()"
      />
      <template v-if="text.trim()">
        <button type="button" class="btn quiet" @click="details">Details</button>
        <button type="button" class="btn" :disabled="busy" @click="submit">Add</button>
      </template>
    </div>
    <div v-if="text.trim()" id="quick-add-found" class="row found" role="status">
      <strong class="clip">{{ entry.title }}</strong>
      <span v-if="tags" class="clip" :title="tags">Tags: {{ tags }}</span>
      <template v-if="understood">
        <span v-if="day" class="fact"><AppIcon name="calendar" :size="14" />{{ day }}</span>
        <span v-if="entry.time" class="fact">{{ entry.time }} {{ zone }}</span>
        <span v-if="entry.priority !== 'normal'" class="fact">{{ entry.priority === 'high' ? 'High' : 'Low' }} priority</span>
        <span v-if="entry.repeat !== 'once'" class="fact">{{ repeatName(entry) }}</span>
        <span v-if="upcoming.length">Next: {{ upcoming.join(' · ') }}</span>
        <label v-if="entry.time" class="row"><input v-model="remind" type="checkbox" />Remind me</label>
        <span v-if="entry.time && remind && custom(entry)">Done sets the next alert.</span>
        <button type="button" class="btn quiet" title="Keep the words as they are" @click="words = true">
          {{ day ? 'No date' : 'Keep words' }}
        </button>
      </template>
      <span v-else class="muted">No date</span>
      <span class="muted">Goes into the note Tasks</span>
      <span v-if="issue" role="alert">{{ issue }}</span>
    </div>
  </div>
</template>
<style scoped>
.quick-add {
  flex: none;
  padding: 4px 16px;
  background: var(--panel);
  border-bottom: 1px solid var(--line);
  color: var(--muted);
}
.quick-add input[type='text'] {
  min-width: 0;
  min-height: 36px;
  color: var(--ink);
  background: none;
  border: 0;
  font-size: 14px;
}
.found {
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 8px;
  min-height: 32px;
  padding: 0 0 4px 24px;
  font-size: 13px;
}
.found > * {
  flex: none;
  max-width: 100%;
  overflow-wrap: anywhere;
}
.found .clip {
  max-width: min(40ch, 100%);
}
.found strong {
  color: var(--ink);
}
.fact {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 8px;
  color: var(--warn);
  background: var(--warn-tint);
  border-radius: 6px;
}
input::placeholder {
  color: var(--muted);
  opacity: 1;
}
</style>
