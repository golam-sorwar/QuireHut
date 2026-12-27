<script setup lang="ts">
import DataStudio from './DataStudio.vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { DataTable } from '@/bindings/DataTable';
defineProps<{ id: string; files: OpenedFile[]; initialLeft: DataTable | null }>();
</script>
<template><DataStudio :id="id" :files="files" :initial-left="initialLeft" /></template>
