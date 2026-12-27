<script setup lang="ts">
import { ref, watch } from 'vue';
import { requestArtwork } from '@/lib/system-care/artwork';
import AppIcon from '@/components/AppIcon.vue';
const props = withDefaults(defineProps<{ token: string; name: string | null; size?: number }>(), { size: 32 });
const image = ref('');
watch(
  () => props.token,
  (token, _, clear) => {
    image.value = '';
    clear(
      requestArtwork(token, (url) => {
        image.value = url;
      }),
    );
  },
  { immediate: true },
);
</script>

<template>
  <span aria-hidden="true" class="native-icon" :style="{ '--side': size + 'px' }">
    <img v-if="image" alt="" :src="image" :width="size" :height="size" @error="image = ''" />
    <span v-else-if="name" class="initial">{{ Array.from(name.trim())[0]?.toLocaleUpperCase() }}</span>
    <AppIcon v-else name="apps" :size="size * 0.72" />
  </span>
</template>

<style scoped>
.native-icon {
  width: var(--side);
  height: var(--side);
  display: inline-grid;
  place-items: center;
  flex: none;
  vertical-align: middle;
}
.initial {
  display: grid;
  place-items: center;
  align-self: stretch;
  justify-self: stretch;
  border-radius: 25%;
  color: var(--action);
  background: color-mix(in srgb, var(--action) 12%, var(--panel));
  font: 500 calc(var(--side) * 0.5)/1 var(--display);
}
</style>
