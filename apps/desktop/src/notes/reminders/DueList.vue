<script setup lang="ts">
import { computed, nextTick, ref, useTemplateRef, watchPostEffect } from 'vue';
import DropMenu from '@/components/work/DropMenu.vue';
import AppIcon from '@/components/AppIcon.vue';
import { alertTarget, desktopMessage, due, end, later, missedRepeats, tomorrow } from './schedule';
import { finishBoth, TaskChanged } from './tasks';
import { notify, openReminder, report } from '@/lib/store';
import type { Reminder } from '@/bindings/Reminder';
import type { NoteFile } from '@/bindings/NoteFile';
import { call } from '@/lib/bridge';
import { decodeLink } from '../links/place';
import { openLinked } from '../jump';
const props = defineProps<{ note?: string; home?: boolean }>();
const visible = computed(() => due.value.filter((r) => !props.note || r.note === props.note));
const items = computed(() => visible.value.map((r) => ({ r, missed: missedRepeats(r) })));
const review = ref('');
const announcement = ref('');
const section = useTemplateRef<HTMLElement>('section');
const heading = useTemplateRef<HTMLElement>('heading');
const status = useTemplateRef<HTMLElement>('status');
watchPostEffect(() => {
  const target = alertTarget.value;
  if (!props.home || !target || !section.value) return;
  const index = visible.value.findIndex((item) => item.id === target.id);
  const row = section.value.querySelectorAll<HTMLElement>('[data-due-row]')[index];
  alertTarget.value = undefined;
  const button = target.action === 'done' ? 'done' : target.action === 'snooze' ? 'later' : '';
  (button ? row?.querySelector<HTMLElement>(`[data-action="${button}"]`) : row)?.focus();
});
const times = (r: Reminder, index: number) => [
  { label: 'In 10 minutes', run: () => void act(r, index, 'later', () => later(r, Date.now(), 10)) },
  { label: 'In 1 hour', run: () => void act(r, index, 'later') },
  { label: 'Tomorrow at ' + (r.time ?? '09:00'), run: () => void act(r, index, 'later', () => tomorrow(r)) },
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
/** Does what was chosen, says it and puts the keyboard on the next reminder. */
async function act(
  r: Reminder,
  index: number,
  action: 'later' | 'done' | 'dismiss',
  run = () => (action === 'later' ? later(r) : finishBoth(r)),
) {
  try {
    await run();
    review.value = '';
    announcement.value =
      action === 'later'
        ? `Reminder snoozed: ${r.title}`
        : action === 'dismiss'
          ? `Reminder ended: ${r.title}`
          : `Reminder marked done: ${r.title}`;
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
    if (e instanceof TaskChanged) review.value = r.id;
    else report(e);
  }
}
</script>
<template>
  <section v-if="items.length" ref="section" class="due" aria-label="Due reminders">
    <h2 v-if="!note" ref="heading" tabindex="-1">Due reminders</h2>
    <p class="muted">{{ desktopMessage(visible) }} You can only get alerts while QuireHut is running.</p>
    <div v-for="({ r, missed }, index) of items" :key="r.id" class="row wrap" data-due-row tabindex="-1">
      <strong class="clip grow">{{ r.title }}</strong>
      <span class="muted">{{ r.shown.at(-1) }} · {{ r.time ?? '09:00' }} {{ r.zone }}</span>
      <span v-if="missed">{{ missed }} earlier {{ missed === 1 ? 'repeat' : 'repeats' }} missed</span>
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
      <DropMenu :label="'Choose when to remind again: ' + r.title" :items="times(r, index)"
        ><template #trigger><AppIcon name="chevron-down" :size="14" /></template
      ></DropMenu>
      <button type="button" class="btn" data-action="done" :aria-label="'Mark done: ' + r.title" @click="act(r, index, 'done')">
        Done
      </button>
      <template v-if="review === r.id">
        <span role="alert">The task changed or has a copy. Nothing was ticked. Open the note to review it.</span>
        <button type="button" class="btn" @click="act(r, index, 'dismiss', () => end(r))">End reminder only</button>
      </template>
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
