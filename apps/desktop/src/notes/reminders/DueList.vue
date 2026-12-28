<script setup lang="ts">
import DropMenu from '@/components/work/DropMenu.vue';
import AppIcon from '@/components/AppIcon.vue';
import { due, later, tomorrow } from './schedule';
import { finishBoth } from './tasks';
import { notify, openReminder, report } from '@/lib/store';
import type { Reminder } from '@/bindings/Reminder';
import type { NoteFile } from '@/bindings/NoteFile';
import { call } from '@/lib/bridge';
import { decodeLink } from '../links/place';
import { openLinked } from '../jump';
defineProps<{ note?: string }>();
const times = (r: Reminder) => [
  { label: 'In 10 minutes', run: () => void later(r, Date.now(), 10).catch(report) },
  { label: 'In 1 hour', run: () => void later(r).catch(report) },
  { label: 'Tomorrow at ' + (r.time ?? '09:00'), run: () => void tomorrow(r).catch(report) },
];
async function follow(r: Reminder) {
  if (!r.note) return;
  if (r.place) {
    try {
      const note = (await call('notebook', { ask: { act: 'read', id: r.note } })) as NoteFile;
      const link = note.links.map(decodeLink).find((p) => p?.key === r.place);
      if (link) {
        const status = await call('placeStatus', { id: link.id });
        if (status === 'found') return await openLinked(link, note.id);
        notify(
          link.name + (status === 'missing' ? ' was moved or deleted' : ' has changed'),
          'Press the link in the note, then Find the file.',
          'error',
        );
      }
    } catch (e) {
      report(e);
    }
  }
  openReminder(r.note);
}
</script>
<template>
  <section v-if="due.some((r) => !note || r.note === note)" class="due" aria-label="Due reminders">
    <h2 v-if="!note">Due reminders</h2>
    <div v-for="r of due.filter((r) => !note || r.note === note)" :key="r.id" class="row wrap">
      <strong class="clip grow">{{ r.title }}</strong>
      <span class="muted">{{ r.shown.at(-1) }} · {{ r.time ?? '09:00' }}</span>
      <button v-if="r.note" type="button" class="btn quiet" @click="follow(r)">Open</button>
      <button type="button" class="btn quiet" title="Remind me in one hour" @click="later(r).catch(report)">Later</button>
      <DropMenu label="Choose when to remind again" :items="times(r)"
        ><template #trigger><AppIcon name="chevron-down" :size="14" /></template
      ></DropMenu>
      <button type="button" class="btn" @click="finishBoth(r).catch(report)">Done</button>
    </div>
  </section>
</template>
<style scoped>
.due {
  display: grid;
  gap: 8px;
  max-height: 200px;
  overflow: auto;
}
.due .row {
  padding: 8px 12px;
  background: var(--tint);
  border-radius: 9px;
  font-size: 13px;
}
</style>
