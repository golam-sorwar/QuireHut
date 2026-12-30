<script setup lang="ts">
import { computed, ref } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import ModalDialog from '@/components/ModalDialog.vue';
import { scheduled } from '../dates';
import { nameOf } from '../notebook';
import { alerts, upcomingDates } from '../reminders/schedule';
import { byDate, shift, today, type Task } from './tasks';

const props = defineProps<{ notes: Map<string, NoteFile>; tasks: Task[]; filtered: boolean; complete: boolean }>();
const emit = defineEmits<{ close: []; open: [id: string]; edit: [task: Task] }>();
const now = Date.now();
const day = today(new Date(now));
const last = shift(day, 6);
const most = ref(10);
const groups = computed(() => {
  const open = props.tasks.filter((t) => t.column !== 'Done' && t.date <= last);
  return [
    { name: 'Overdue tasks', tasks: open.filter((t) => t.date && t.date < day).sort(byDate) },
    { name: 'Tasks due in the next 7 days', tasks: open.filter((t) => t.date >= day).sort(byDate) },
    { name: 'Tasks without a date', tasks: open.filter((t) => !t.date) },
  ];
});
const recent = computed(() => {
  const end = Date.now();
  return [...props.notes.values()].filter((n) => n.modified > end - 7 * 86400000 && n.modified <= end);
});
const clock = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
const reminders = computed(() => {
  const rows = [];
  let skipped = 0;
  for (const r of alerts.value) {
    if (r.state === 'done') continue;
    try {
      // A due reminder stays due until dismissed. For a series, show just the next alert, not the original date.
      const due = r.state === 'due';
      let at = r.laterUntil;
      if (at === null) {
        const date = due ? (r.shown.at(-1) ?? r.date) : upcomingDates(r, now)[0];
        if (!date) continue;
        at = scheduled(r, date);
      }
      if (!due && today(new Date(at)) > last) continue;
      const label = due ? 'Due' : r.laterUntil !== null ? 'Snoozed' : 'Next';
      rows.push({
        id: r.id,
        title: r.title,
        note: r.note && props.notes.get(r.note),
        at,
        when: label + ' · ' + clock.format(at),
      });
    } catch {
      skipped++;
    }
  }
  return { rows: rows.sort((a, b) => a.at - b.at), skipped };
});
function open(note: NoteFile) {
  emit('close');
  emit('open', note.id);
}
</script>
<template>
  <ModalDialog title="Weekly review" @close="emit('close')">
    <p>{{ day }} – {{ last }} · Reminder times are local.</p>
    <p v-if="filtered" class="muted">Your filters apply to tasks only.</p>
    <p v-if="!complete" role="status">Some notes could not be checked. Close the review and refresh.</p>
    <div class="scroll review" tabindex="0" aria-label="Weekly review details">
      <section v-for="group in groups" :key="group.name" :aria-label="group.name">
        <h3>{{ group.name }} · {{ group.tasks.length }}</h3>
        <button
          v-for="task in group.tasks.slice(0, most)"
          :key="task.key"
          type="button"
          title="Edit task"
          @click="
            emit('close');
            emit('edit', task);
          "
        >
          {{ task.title }}
          <span class="muted">{{ [task.date, task.time, task.source].filter(Boolean).join(' · ') }}</span>
        </button>
        <button v-if="group.tasks.length > most" type="button" class="btn" @click="most += 50">Show more tasks</button>
      </section>
      <section aria-label="Reminders due or in the next 7 days">
        <h3>Reminders due or in the next 7 days · {{ reminders.rows.length }}</h3>
        <p v-if="reminders.skipped" role="status">Could not check some reminder times. Left out: {{ reminders.skipped }}.</p>
        <template v-for="r in reminders.rows.slice(0, most)" :key="r.id">
          <button v-if="r.note" type="button" title="Open note" @click="open(r.note)">
            {{ r.title }}<span class="muted">{{ r.when }} · {{ nameOf(r.note) }}</span>
          </button>
          <p v-else>
            {{ r.title }}<span class="muted">{{ r.when }}</span>
          </p>
        </template>
        <button v-if="reminders.rows.length > most" type="button" class="btn" @click="most += 50">Show more reminders</button>
      </section>
      <section aria-label="Notes changed in the last 7 days">
        <h3>Notes changed in the last 7 days · {{ recent.length }}</h3>
        <button v-for="n in recent.slice(0, most)" :key="n.id" type="button" title="Open note" @click="open(n)">
          {{ nameOf(n) }}<span class="muted">{{ clock.format(n.modified) }}</span>
        </button>
        <button v-if="recent.length > most" type="button" class="btn" @click="most += 50">Show more notes</button>
      </section>
    </div>
    <div class="actions"><button type="button" class="btn" autofocus @click="emit('close')">Close</button></div>
  </ModalDialog>
</template>
<style scoped>
.review {
  max-height: 55vh;
  overflow-wrap: anywhere;
}
section + section {
  margin-top: var(--gap-4);
}
h3 {
  font-size: var(--text-l);
  margin: 0 0 var(--gap-1);
}
section button:not(.btn),
section p {
  display: block;
  width: 100%;
  text-align: left;
  padding: var(--gap-2);
  border-top: 1px solid var(--line);
}
section button:hover {
  background: var(--tint);
}
.muted {
  display: block;
  font-size: var(--text-s);
}
</style>
