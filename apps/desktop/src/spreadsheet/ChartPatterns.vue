<script setup lang="ts">
defineProps<{ prefix: string; colours: string[] }>();
// Each key uses the same tile as its marks, even in a standalone SVG.
const marks = [
  '',
  'M0 8L8 0',
  'M4 2v4',
  'M0 4h8',
  'M0 0L8 8',
  'M4 0v8',
  'M0 4h8M4 0v8',
  'M0 0L8 8M0 8L8 0',
  'M0 2h8M0 6h8',
  'M0 6L4 2L8 6',
  'M2 0v8M6 0v8',
  'M4 1L7 4L4 7L1 4Z',
  'M0 1h8M0 7h8',
  'M1 7L4 1L7 7',
  'M2 2h4v4h-4Z',
  'M0 4a4 4 0 1 0 8 0a4 4 0 1 0 -8 0',
];
</script>
<template>
  <defs>
    <pattern v-for="(colour, i) in colours" :key="i" :id="`${prefix}-${i}`" patternUnits="userSpaceOnUse" width="8" height="8">
      <rect width="8" height="8" :fill="colour" />
      <template v-if="marks[i]">
        <path :d="marks[i]" fill="none" stroke="black" stroke-opacity=".55" stroke-width="2.5" />
        <path :d="marks[i]" fill="none" stroke="white" stroke-width="1.25" />
      </template>
    </pattern>
  </defs>
</template>
