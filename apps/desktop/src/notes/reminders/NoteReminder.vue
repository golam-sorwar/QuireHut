<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { Reminder } from '@/bindings/Reminder';
import ModalDialog from '@/components/ModalDialog.vue';
import { report } from '@/lib/store';
import { localDate, scheduled } from '../dates';
import { alerts, saveReminder, due, upcomingDates } from './schedule';
import { decodeLink, label, type Place } from '../links/place';
import { reminderLabel } from '../organize';
import { editTaskReminder, matchTasks, ofPlace, ofTask, placeSign, TaskChanged, taskControlsRepeat } from './tasks';
import DueList from './DueList.vue';
const props = defineProps<{ note: NoteFile | null; save: () => Promise<boolean> }>();
const emit = defineEmits<{ due: [ids: string[]]; done: [ids: string[]] }>();
watch(
  [() => props.note?.id, () => props.note?.revision, () => alerts.value.some((r) => ofTask(r) && r.note === props.note?.id)],
  ([id, revision, linked]) => {
    if (id && revision && linked && props.note) void matchTasks(props.note, { external: true }).catch(report);
  },
  { immediate: true },
);
watch(
  alerts,
  () => {
    emit(
      'due',
      due.value.flatMap((r) => (r.note ? [r.note] : [])),
    );
    emit(
      'done',
      alerts.value.filter((r) => r.state === 'done').flatMap((r) => (r.note ? [r.note] : [])),
    );
  },
  { immediate: true },
);
const places = computed(() => props.note?.links.map(decodeLink).filter((p): p is Place => !!p) ?? []);
const own = computed(() => alerts.value.filter((r) => r.note === props.note?.id && r.state !== 'done'));
/** A line in a note can have its own alert, and so can a place in another file. The one of the whole note comes first. */
const current = computed(() => own.value.find((r) => !ofTask(r) && !ofPlace(r)));
const draft = ref<Reminder | null>(null),
  busy = ref(false);
const linkedRepeat = ref(false);
let revision = '';
const issue = ref('');
const local = ref('');
const zones = computed(() => [
  ...new Set([local.value, draft.value?.zone, 'UTC', ...(Intl.supportedValuesOf?.('timeZone') ?? [])].filter(Boolean)),
]);
watch(
  () => draft.value?.id,
  () => {
    local.value = Intl.DateTimeFormat().resolvedOptions().timeZone;
    issue.value = '';
  },
);
function choice(day: number) {
  const r = draft.value;
  if (!r) return;
  const today = localDate(Date.now(), r.zone);
  r.date = new Date(Date.parse(today + 'T00:00:00Z') + day * 86400000).toISOString().slice(0, 10);
  r.time = day === 0 ? '15:00' : null;
}
async function change(r: Reminder) {
  if (!(await props.save())) return;
  await nextTick();
  const now = own.value.find((item) => item.id === r.id);
  if (!now || !props.note) return;
  revision = props.note.revision;
  linkedRepeat.value = taskControlsRepeat(props.note, now);
  draft.value = { ...now };
}
/** `task` names something to do in another file. It never takes the place of an alert that the note already has. */
async function open(key?: string, task?: string) {
  if (!props.note || !(await props.save())) return;
  await nextTick();
  const n = props.note;
  if (!n?.id) return;
  linkedRepeat.value = false;
  if (current.value && task === undefined) {
    const place = places.value.find((p) => p.key === (key ?? current.value?.place))?.key;
    draft.value = { ...current.value, place };
    return;
  }
  // The same place was sent here before. Its reminder is changed, so that it never rings twice.
  const before =
    task === undefined
      ? undefined
      : own.value.find((r) => !ofTask(r) && (key ? r.place === key : ofPlace(r) && !r.place && r.title === task.slice(0, 240)));
  if (before) {
    draft.value = { ...before };
    return;
  }
  draft.value = {
    id: (task === undefined ? '' : placeSign) + crypto.randomUUID(),
    title: (task || n.title || 'Untitled note').slice(0, 240),
    date: '',
    time: null,
    repeat: 'once',
    zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    note: n.id,
    place: places.value.find((p) => p.key === key)?.key ?? (places.value.length === 1 ? places.value[0]?.key : undefined),
    state: 'waiting',
    laterUntil: null,
    shown: [],
  };
  choice(1);
}
const upcoming = computed(() => {
  const r = draft.value;
  if (!r?.date || r.repeat === 'once') return [];
  try {
    const rule = { ...r, time: r.time || null };
    return upcomingDates(rule).map((d) =>
      new Date(scheduled(rule, d)).toLocaleString(undefined, { timeZone: r.zone, dateStyle: 'medium', timeStyle: 'short' }),
    );
  } catch {
    return [];
  }
});
async function submit() {
  const r = draft.value;
  if (!r || !r.title.trim() || busy.value) return;
  busy.value = true;
  try {
    r.time = r.time || null;
    scheduled(r);
    const next = { ...r, title: r.title.trim() };
    if (ofTask(r)) await editTaskReminder(next, revision);
    else await saveReminder(next);
    draft.value = null;
  } catch (e) {
    if (e instanceof TaskChanged) issue.value = e.message;
    else report(e);
  } finally {
    busy.value = false;
  }
}
defineExpose({ open });
</script>
<template>
  <div v-if="note && own.length" class="remind">
    <button v-if="current" type="button" class="btn quiet" :disabled="!note.id && !note.title && !note.text" @click="open()">
      {{ reminderLabel(current) }} · {{ current.repeat.charAt(0).toUpperCase() + current.repeat.slice(1) }}
    </button>
    <button v-for="r in own.filter((r) => r !== current)" :key="r.id" type="button" class="btn quiet clip" @click="change(r)">
      {{ reminderLabel(r) }} · {{ r.title }}
    </button>
    <DueList v-if="note.id" :note="note.id" />
  </div>
  <ModalDialog v-if="draft" title="Remind me" @close="draft = null">
    <form @submit.prevent="submit">
      <label>Title<input class="input" v-model="draft.title" aria-label="Reminder title" maxlength="240" required /></label>
      <div class="row wrap">
        <button type="button" class="btn" @click="choice(0)">This afternoon</button>
        <button type="button" class="btn" @click="choice(1)">Tomorrow</button>
        <button type="button" class="btn" @click="choice(7)">Next week</button>
      </div>
      <div class="row wrap">
        <label>Pick a date<input type="date" v-model="draft.date" required class="input" /></label>
        <label>Time<input type="time" v-model="draft.time" class="input" /></label>
        <label v-if="!linkedRepeat"
          >Repeat<select v-model="draft.repeat" class="input">
            <option value="once">Once</option>
            <option value="daily">Daily</option>
            <option value="weekdays">Weekdays</option>
            <option value="weekly">Weekly</option>
            <option value="monthly">Monthly</option>
          </select></label
        >
      </div>
      <p v-if="linkedRepeat" class="muted">This alert follows a repeating task. Edit its repeat on the board.</p>
      <label v-if="places.length"
        >Open when due<select v-model="draft.place" class="input">
          <option :value="undefined">This note</option>
          <option v-for="p in places" :key="p.key" :value="p.key">{{ label(p) }}</option>
        </select></label
      >
      <label
        >Time zone<select v-model="draft.zone" class="input" aria-label="Time zone">
          <option v-for="zone of zones" :key="zone" :value="zone">{{ zone }}{{ zone === local ? ' (local)' : '' }}</option>
        </select></label
      >
      <p class="muted">Changing the zone keeps the time shown. Without a time, reminders are due at 09:00.</p>
      <div v-if="upcoming.length">
        Next dates
        <ul>
          <li v-for="date of upcoming" :key="date">{{ date }}</li>
        </ul>
      </div>
      <p>
        QuireHut reminds you while it is running. Nothing appears while it is closed or the computer sleeps. A missed reminder
        appears once when you are back.
      </p>
      <p v-if="issue" role="alert">{{ issue }}</p>
      <div class="actions">
        <button type="button" class="btn" @click="draft = null">Cancel</button
        ><button type="submit" class="btn primary" :disabled="busy || !draft.title.trim()">Save reminder</button>
      </div>
    </form>
  </ModalDialog>
</template>
<style scoped>
form {
  display: grid;
  gap: 16px;
}
label {
  display: grid;
  gap: 4px;
  font-size: 13px;
}
.remind {
  padding: 4px 12px;
  max-height: 148px;
  overflow: auto;
}
</style>
