<script setup lang="ts">
import { onMounted, onBeforeUnmount } from 'vue';
import { onReminderAction, onReminderTick } from '@/lib/bridge';
import { report } from '@/lib/store';
import { check, openAlert } from './schedule';
const stops: (() => void)[] = [];
let closed = false;
let warned = false;
function refresh() {
  void check().then(
    () => {
      warned = false;
    },
    (error) => {
      if (!warned) report(error);
      warned = true;
    },
  );
}
onMounted(() => {
  function keep(unlisten: () => void) {
    if (closed) unlisten();
    else stops.push(unlisten);
  }
  void onReminderAction((id, action) => void openAlert(id, action).catch(report)).then(keep, report);
  void onReminderTick(refresh).then(keep, report);
  refresh();
  document.addEventListener('visibilitychange', refresh);
  window.addEventListener('focus', refresh);
});
onBeforeUnmount(() => {
  closed = true;
  for (const stop of stops) stop();
  document.removeEventListener('visibilitychange', refresh);
  window.removeEventListener('focus', refresh);
});
</script>
<template><slot /></template>
