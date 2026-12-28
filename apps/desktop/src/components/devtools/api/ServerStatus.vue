<script setup lang="ts">
import { onActivated, onBeforeUnmount, onDeactivated, onMounted } from 'vue';
import type { ApiProject } from '@/bindings/ApiProject';
import { mock, refresh, stop } from './mock';

defineProps<{ project: ApiProject }>();
let poll: ReturnType<typeof setInterval> | undefined;

function listen() {
  if (poll) return;
  void refresh();
  poll = setInterval(() => {
    if (mock.port && !document.hidden) void refresh();
  }, 2500);
}
function pause() {
  clearInterval(poll);
  poll = undefined;
}
onMounted(listen);
onActivated(listen);
onDeactivated(pause);
onBeforeUnmount(pause);
</script>
<template>
  <span v-if="mock.port" class="address selectable" aria-label="Server address">http://127.0.0.1:{{ mock.port }}</span>
  <span v-else class="hint">Server stopped</span>
  <button v-if="mock.port" class="btn" type="button" :disabled="mock.busy" @click="stop">Stop server</button>
  <span v-if="mock.warning" class="warning" role="alert">{{ mock.warning }}</span>
</template>
<style scoped>
.address {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  font-family: var(--mono);
  font-size: 13px;
  font-variant-numeric: tabular-nums;
}
.warning {
  font-size: 13px;
  color: var(--warn);
}
</style>
