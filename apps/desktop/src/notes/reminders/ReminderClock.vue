<script setup lang="ts">
import { onMounted, onBeforeUnmount } from 'vue';
import { report } from '@/lib/store';
import { check } from './schedule';
let timer: number;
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
  refresh();
  timer = window.setInterval(refresh, 30000);
  document.addEventListener('visibilitychange', refresh);
  window.addEventListener('focus', refresh);
});
onBeforeUnmount(() => {
  window.clearInterval(timer);
  document.removeEventListener('visibilitychange', refresh);
  window.removeEventListener('focus', refresh);
});
</script>
<template><slot /></template>
