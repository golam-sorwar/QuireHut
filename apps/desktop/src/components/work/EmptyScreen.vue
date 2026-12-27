<script setup lang="ts">
import type { WorkAction } from './action';
defineProps<{ sentence: string; primary: WorkAction; example: WorkAction }>();
</script>
<template>
  <section class="stack">
    <p>{{ sentence }}</p>
    <button type="button" class="btn primary" :disabled="primary.disabled" @click="primary.run()">{{ primary.label }}</button>
    <button type="button" class="btn quiet" :disabled="example.disabled" @click="example.run()">{{ example.label }}</button>
  </section>
</template>
<style scoped>
section {
  justify-items: center;
  text-align: center;
  padding: 32px 16px;
  margin: auto;
  overflow-wrap: anywhere;
  grid-template-columns: minmax(0, 1fr);
}
p {
  font: 600 20px/1.3 var(--display);
  text-wrap: balance;
  margin-bottom: 4px;
}
button {
  white-space: normal;
  max-width: 100%;
}
</style>
