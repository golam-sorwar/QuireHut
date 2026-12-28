<script setup lang="ts">
import { computed, nextTick, ref, useTemplateRef } from 'vue';
import { due, finish, later } from './schedule';
import { openReminder, report } from '@/lib/store';
import type { Reminder } from '@/bindings/Reminder';
import type { NoteFile } from '@/bindings/NoteFile';
import { call } from '@/lib/bridge';
import { decodeLink } from '../links/place';
import { openLinked } from '../jump';
const props = defineProps<{ note?: string }>();
const items = computed(() => due.value.filter((r) => !props.note || r.note === props.note));
const announcement = ref('');
const section = useTemplateRef<HTMLElement>('section');
const heading = useTemplateRef<HTMLElement>('heading');
const status = useTemplateRef<HTMLElement>('status');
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
async function act(r: Reminder, index: number, action: 'later' | 'done') {
  try {
    if (action === 'later') await later(r);
    else await finish(r);
    announcement.value = action === 'later' ? `Reminder snoozed: ${r.title}` : `Reminder marked done: ${r.title}`;
    await nextTick();
    const rows = section.value?.querySelectorAll<HTMLElement>('[data-due-row]');
    if (rows && rows.length > 0) {
      const targetRow = rows[Math.min(index, rows.length - 1)]!;
      const btn =
        targetRow.querySelector<HTMLButtonElement>(`button[data-action="${action}"]`) ??
        targetRow.querySelector<HTMLButtonElement>('button');
      btn?.focus();
    } else if (heading.value) {
      heading.value.focus();
    } else {
      status.value?.focus();
    }
  } catch (e) {
    report(e);
  }
}
</script>
<template>
  <section v-if="items.length" ref="section" class="due" aria-label="Due reminders">
    <h2 v-if="!note" ref="heading" tabindex="-1">Due reminders</h2>
    <div v-for="(r, index) of items" :key="r.id" class="row wrap" data-due-row>
      <strong class="clip grow">{{ r.title }}</strong>
      <span class="muted">{{ r.shown.at(-1) }} · {{ r.time ?? '09:00' }}</span>
      <button v-if="r.note" type="button" class="btn quiet" :aria-label="'Open ' + r.title" @click="follow(r)">Open</button>
      <button
        type="button"
        class="btn quiet"
        data-action="later"
        title="Remind me in one hour"
        :aria-label="'Remind later: ' + r.title"
        @click="act(r, index, 'later')"
      >
        Later
      </button>
      <button
        type="button"
        class="btn"
        data-action="done"
        :aria-label="'Mark done: ' + r.title"
        @click="act(r, index, 'done')"
      >
        Done
      </button>
    </div>
  </section>
  <p ref="status" class="sr" role="status" aria-live="polite" tabindex="-1">{{ announcement }}</p>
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
