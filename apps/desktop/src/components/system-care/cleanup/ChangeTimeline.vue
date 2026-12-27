<script setup lang="ts">
import { timeline, eventLabel } from '@/lib/system-care/timeline';
import CareIcon from '../CareIcon.vue';
</script>
<template>
  <details v-if="timeline.length" class="coverage" data-testid="sc-timeline">
    <summary>Changes this session · {{ timeline.length }}</summary>
    <p class="hint">Last 64 actions in this window. Closing the window clears this list. It keeps no file names.</p>
    <ol class="care-list scroll" tabindex="0" aria-label="Recent changes">
      <li v-for="(entry, index) in timeline" :key="index">
        <CareIcon
          :name="entry.kind === 'speed' || entry.kind === 'speedUndo' ? 'speed' : entry.kind === 'uninstall' ? 'apps' : 'safety'"
          style="width: 36px"
        />
        <span class="grow">
          <strong>{{ entry.completed === 0 ? 'No verified changes' : eventLabel(entry.kind)[0] }}</strong>
          <span v-if="entry.total != null"> · {{ entry.completed }} of {{ entry.total }}</span>
          <span class="hint"
            >{{ entry.total !== entry.completed ? 'Check the result for skipped or unverified files. ' : ''
            }}{{ eventLabel(entry.kind)[1] }}</span
          >
        </span>
        <time>{{ new Date(entry.time).toLocaleString() }}</time>
      </li>
    </ol>
    <button class="btn" type="button" @click="timeline = []">Clear this list</button>
  </details>
</template>
<style scoped>
.grow .hint {
  display: block;
  margin-top: 3px;
}
time {
  font-variant-numeric: tabular-nums;
  text-align: end;
}
</style>
