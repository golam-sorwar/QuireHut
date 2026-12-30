<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { shift, byDate, type Task } from '../board/tasks';
const props = defineProps<{ tasks: Task[]; now: string; period: 'Month' | 'Week'; compact?: boolean }>();
const emit = defineEmits<{ create: [date: string]; edit: [Task]; drag: [Task]; drop: [date: string, time?: string] }>();
const cursor = ref(props.now);
const calendar = useTemplateRef<HTMLElement>('calendar');
const narrow = ref(false);
let observer: ResizeObserver | undefined;
onMounted(() => {
  if (props.compact || !calendar.value || typeof ResizeObserver === 'undefined') return;
  observer = new ResizeObserver(([entry]) => {
    if (entry) narrow.value = entry.contentRect.width < 650;
  });
  observer.observe(calendar.value);
});
onBeforeUnmount(() => observer?.disconnect());
/** Days that show every task. The others stop after twenty. */
const full = ref<ReadonlySet<string>>(new Set());
const format = (day: string, opts: Intl.DateTimeFormatOptions) =>
  new Date(day).toLocaleDateString(undefined, { ...opts, timeZone: 'UTC' });
const week = computed(() => props.period === 'Week' && !props.compact);
const month = computed(() => cursor.value.slice(0, 7));
const days = computed(() => {
  const day = week.value ? cursor.value : month.value + '-01';
  const first = shift(day, -((new Date(day).getUTCDay() + 6) % 7));
  return Array.from({ length: week.value ? 7 : 42 }, (_, i) => shift(first, i));
});
const title = computed(() => format(cursor.value, { month: 'long', year: 'numeric' }));
const grouped = computed(() => {
  const byDay = new Map<string, Task[]>();
  for (const t of props.tasks.filter((t) => t.date && t.column !== 'Done').sort(byDate)) {
    const entries = byDay.get(t.date) ?? [];
    entries.push(t);
    byDay.set(t.date, entries);
  }
  return byDay;
});
const next = computed(() =>
  [...grouped.value]
    .filter(([date]) => date >= props.now)
    .flatMap(([, rows]) => rows)
    .slice(0, 8),
);
function step(dir: number) {
  if (week.value) cursor.value = shift(cursor.value, 7 * dir);
  else {
    const first = new Date(month.value + '-01');
    first.setUTCMonth(first.getUTCMonth() + dir);
    cursor.value = first.toISOString().slice(0, 10);
  }
}
const hour = (n: number) => String(n).padStart(2, '0') + ':00';
const timed = (day: string, n: number) =>
  grouped.value.get(day)?.filter((t) => (n < 0 ? !t.time : t.time && +t.time.slice(0, 2) === n));
</script>
<template>
  <section ref="calendar" class="schedule scroll" :class="{ compact }" aria-label="Task calendar">
    <header class="row">
      <h2 class="grow">{{ title }}</h2>
      <button type="button" class="icon-btn" :aria-label="'Previous ' + (week ? 'week' : 'month')" @click="step(-1)">
        <AppIcon name="left" :size="16" />
      </button>
      <button type="button" class="icon-btn" :aria-label="'Next ' + (week ? 'week' : 'month')" @click="step(1)">
        <AppIcon name="chevron" :size="16" />
      </button>
    </header>
    <div v-if="week && !narrow" class="week">
      <div class="top"></div>
      <button
        type="button"
        class="top"
        v-for="day in days"
        :key="day"
        :aria-current="day === now ? 'date' : undefined"
        :data-day="day"
        @click="emit('create', day)"
      >
        {{ format(day, { weekday: 'short', day: 'numeric' }) }}
      </button>
      <template v-for="slot of 25" :key="slot">
        <span class="aside muted">{{ slot === 1 ? 'All day' : hour(slot - 2) }}</span>
        <div
          v-for="day in days"
          :key="day"
          class="slot"
          @dragover.prevent
          @drop.prevent="emit('drop', day, slot === 1 ? '' : hour(slot - 2))"
        >
          <button
            v-for="task in timed(day, slot - 2)"
            :key="task.key"
            :data-task-key="task.key"
            :data-revision="task.revision"
            class="event"
            type="button"
            draggable="true"
            @dragstart="emit('drag', task)"
            @click="emit('edit', task)"
          >
            {{ task.time }} {{ task.title }}
          </button>
        </div>
      </template>
    </div>
    <div v-else :class="narrow ? 'agenda' : 'month'">
      <strong class="weekday muted" v-for="day in narrow ? [] : days.slice(0, 7)" :key="day">{{
        format(day, { weekday: compact ? 'narrow' : 'short' })
      }}</strong>
      <div class="day" v-for="day in days" :key="day" :data-day="day" @dragover.prevent @drop.prevent="emit('drop', day)">
        <button
          type="button"
          class="number"
          :class="{ outside: !day.startsWith(month), dotted: compact && grouped.has(day) }"
          :aria-current="day === now ? 'date' : undefined"
          :aria-label="'Add task on ' + day"
          @click="emit('create', day)"
        >
          {{ narrow ? format(day, { weekday: 'short', month: 'short', day: 'numeric' }) : Number(day.slice(-2)) }}
        </button>
        <template v-if="!compact">
          <button
            v-for="task in grouped.get(day)?.slice(0, full.has(day) ? undefined : 20)"
            :key="task.key"
            :data-task-key="task.key"
            :data-revision="task.revision"
            class="event clip"
            type="button"
            draggable="true"
            :title="task.title"
            @dragstart="emit('drag', task)"
            @click="emit('edit', task)"
          >
            {{ task.time }} {{ task.title }}
          </button>
          <button
            v-if="!full.has(day) && (grouped.get(day)?.length ?? 0) > 20"
            type="button"
            class="btn quiet"
            @click="full = new Set([...full, day])"
          >
            {{ grouped.get(day)!.length - 20 }} more
          </button>
        </template>
      </div>
    </div>
    <template v-if="compact">
      <h3>Next</h3>
      <p v-if="!next.length" class="muted">No upcoming tasks.</p>
      <button
        v-for="task in next"
        :key="task.key"
        :data-task-key="task.key"
        :data-revision="task.revision"
        type="button"
        class="upcoming"
        :data-priority="task.priority"
        @click="emit('edit', task)"
      >
        <span v-if="task.priority === 'high' || task.priority === 'low'" class="sr">{{
          task.priority === 'high' ? 'High priority' : 'Low priority'
        }}</span>
        <span class="muted">{{
          task.date === now ? task.time || 'Today' : format(task.date, { month: 'short', day: 'numeric' })
        }}</span>
        <span class="clip">{{ task.title }}</span>
      </button>
    </template>
  </section>
</template>
<style scoped>
.schedule {
  flex: 1;
  padding: 16px;
  background: var(--panel);
  height: 100%;
  font-size: 13px;
}
header {
  margin-bottom: 12px;
}
h2 {
  font-size: 16px;
}
h3 {
  margin: 16px 0 8px;
  font-size: 14px;
}
.month,
.week {
  display: grid;
  grid-template-columns: repeat(7, minmax(0, 1fr));
}
.week {
  grid-template-columns: 64px repeat(7, minmax(0, 1fr));
}
.day,
.slot {
  padding: 4px;
  min-height: 84px;
  border-top: 1px solid var(--line);
  border-left: 1px solid var(--line);
}
.slot {
  min-height: 48px;
}
.aside,
.top {
  padding: 8px;
  font-size: 12px;
}
.top {
  font-weight: 600;
  position: sticky;
  top: 0;
  background: var(--panel);
}
.weekday {
  text-align: center;
  padding: 4px 0;
  font-weight: 500;
}
.number {
  position: relative;
  width: 28px;
  height: 28px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  margin-bottom: 4px;
}
.number:hover,
.upcoming:hover,
.event:hover {
  background: var(--sunken);
}
.outside {
  color: var(--muted);
}
[aria-current='date'] {
  background: var(--warn-tint);
  color: var(--warn);
  font-weight: 600;
}
.number[aria-current='date'] {
  color: #fff;
  background: #a84d10;
}
.dotted:after {
  content: '';
  position: absolute;
  bottom: -3px;
  background: var(--warn);
  border-radius: 50%;
  width: 4px;
  height: 4px;
}
.event {
  display: block;
  width: 100%;
  padding: 4px 8px;
  margin-bottom: 4px;
  text-align: left;
  background: var(--warn-tint);
  color: var(--warn);
  border-radius: 6px;
  overflow-wrap: anywhere;
  font-size: 12px;
}
.compact {
  width: clamp(222px, 21%, 310px);
  flex: none;
  border-left: 1px solid var(--line);
}
.compact h2 {
  font-size: 14px;
}
.compact .day {
  display: grid;
  place-items: center;
  border: 0;
  padding: 0;
  min-height: 34px;
}
.compact .number {
  font-size: 12px;
}
.agenda .day {
  min-height: auto;
  border-left: 0;
}
.agenda .number {
  width: auto;
  padding: 0 8px;
  border-radius: var(--r-s);
}
.agenda .event {
  white-space: normal;
}
.upcoming {
  display: grid;
  width: 100%;
  grid-template-columns: 52px minmax(0, 1fr);
  gap: 8px;
  text-align: left;
  margin-bottom: 12px;
  padding: 4px 8px;
  border-left: 3px solid var(--line);
}
.upcoming[data-priority='high'] {
  border-color: var(--danger);
}
.upcoming[data-priority='low'] {
  border-color: var(--warn);
}
</style>
