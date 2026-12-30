<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import SmartLists from '../reminders/SmartLists.vue';
import type { Notes } from '../list/notes';
import type { groupsOf } from '../organize';
import type Planner from './Planner.vue';
/** The tools above Today, Board and Calendar. */
const props = defineProps<{
  view: 'Today' | 'Board' | 'Calendar';
  planner: InstanceType<typeof Planner> | null;
  groups: ReturnType<typeof groupsOf>;
  of?: Notes;
}>();
const folder = defineModel<string>('folder', { required: true }),
  tag = defineModel<string>('tag', { required: true }),
  priority = defineModel<string>('priority', { required: true }),
  beside = defineModel<boolean>('beside', { required: true }),
  period = defineModel<'Week' | 'Month'>('period', { required: true });
const tags = computed(() => {
  const names = new Set(props.groups.tags.keys());
  for (const name of props.planner?.lineTags ?? []) names.add(name);
  // Keep a filter visible even when the last matching task was just edited.
  if (tag.value) names.add(tag.value);
  return names;
});
</script>
<template>
  <ToolRow>
    <ToolButton name="Undo" hint="Undo task change" icon="undo" :disabled="!planner?.restore" @click="planner?.undo()" />
    <ToolButton name="Redo task change" icon="redo" :disabled="!planner?.repeatMove" @click="planner?.redo()" />
    <span class="separator" />
    <label class="pick" :class="{ set: folder }" title="Folder"
      ><AppIcon name="folder" :size="18" />
      <select aria-label="Task folder" v-model="folder">
        <option value="">All folders</option>
        <option v-if="folder && !groups.folders.has(folder)" :value="folder">{{ folder }}</option>
        <option v-for="[name] in groups.folders" :key="name">{{ name }}</option>
      </select>
    </label>
    <label class="pick" :class="{ set: tag }" title="Filter by note tag or #tag on a task line"
      ><AppIcon name="tag" :size="18" />
      <select aria-label="Task tag" v-model="tag">
        <option value="">All tags</option>
        <option v-for="name in tags" :key="name">{{ name }}</option>
      </select>
    </label>
    <label class="pick" :class="{ set: priority }" title="Priority"
      ><AppIcon name="flag" :size="18" />
      <select v-model="priority" aria-label="Task priority">
        <option value="">All priorities</option>
        <option value="high">High</option>
        <option value="normal">Normal</option>
        <option value="low">Low</option>
      </select>
    </label>
    <SmartLists :of="of" v-model:folder="folder" v-model:tag="tag" v-model:priority="priority" />
    <span v-if="view !== 'Today'" class="separator" />
    <ToolButton
      v-if="view === 'Board'"
      name="Calendar beside"
      hint="Show the calendar beside the board"
      icon="calendar"
      :on="beside"
      @click="beside = !beside"
    />
    <template v-else-if="view === 'Calendar'">
      <button class="btn quiet" :aria-pressed="period === 'Month'" @click="period = 'Month'">
        <AppIcon name="calendar" :size="18" />Month
      </button>
      <button class="btn quiet" :aria-pressed="period === 'Week'" @click="period = 'Week'">
        <AppIcon name="week" :size="18" />Week
      </button>
    </template>
    <span class="grow" />
    <ToolGroup :rank="1" :line="false">
      <button class="btn quiet" type="button" :disabled="!planner || planner.loading || planner.busy" @click="planner?.review()">
        <AppIcon name="week" :size="18" />Weekly review
      </button>
      <ToolButton name="Refresh" hint="Read the notes again" icon="retry" @click="planner?.refresh()" />
      <ToolButton name="Import calendar" icon="import" @click="planner?.importCalendar()" />
      <ToolButton name="Export calendar" icon="export" @click="planner?.exportCalendar()" />
    </ToolGroup>
  </ToolRow>
</template>
<style scoped>
.pick {
  display: inline-flex;
  flex: none;
  align-items: center;
  height: 32px;
  padding-left: 8px;
  border-radius: var(--r-s);
}
.pick:hover,
.pick.set {
  background: var(--panel);
}
.pick.set {
  color: var(--accent);
}
.pick select {
  max-width: 128px;
}
@container (max-width:1040px) {
  .pick:not(.set):not(:focus-within) {
    position: relative;
    width: 32px;
  }
  .pick:not(.set):not(:focus-within) select {
    position: absolute;
    inset: 0;
    width: 100%;
    opacity: 0;
  }
}
</style>
