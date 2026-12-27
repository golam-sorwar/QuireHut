<script setup lang="ts">
import { due, finish, later } from './schedule';
import { openReminder, report } from '@/lib/store';
import type { Reminder } from '@/bindings/Reminder';
import type { NoteFile } from '@/bindings/NoteFile';
import { call } from '@/lib/bridge';
import { decodeLink } from '../links/place';
import { openLinked } from '../jump';
defineProps<{ note?: string }>();
async function follow(r: Reminder) {
  if (!r.note) return;
  if (r.place) {
    try {
      const note = (await call('notebook', { ask: { act: 'read', id: r.note } })) as NoteFile;
      const link = note.links.map(decodeLink).find((p) => p?.key === r.place);
      if (link && (await call('placeStatus', { id: link.id })) === 'found') return await openLinked(link, note.id);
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
      <button type="button" class="btn" @click="finish(r).catch(report)">Done</button>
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
