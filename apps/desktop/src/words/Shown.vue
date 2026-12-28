<script setup lang="ts">
import { computed, provide } from 'vue';
import { tabVisible, useVisible } from '@/lib/shortcuts';

/** Two views share this tab. The one that is put aside keeps its work, but gives up the keyboard. */
const props = defineProps<{ on: boolean }>();
const outer = useVisible();
provide(
  tabVisible,
  computed(() => outer.value && props.on),
);
</script>
<template>
  <div v-show="on" class="shown"><slot /></div>
</template>
<style scoped>
.shown {
  height: 100%;
  min-width: 0;
}
</style>
