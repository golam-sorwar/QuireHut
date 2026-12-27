<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';

const props = defineProps<{ visible: boolean }>();
const showing = ref(false);
const windowOnly = ref(false);
let ownsScreen = false;
let attempt = 0;
async function darken() {
  if (!props.visible || showing.value) return;
  showing.value = true;
  const current = ++attempt;
  windowOnly.value = false;
  if (document.fullscreenElement) return;
  try {
    await document.documentElement.requestFullscreen();
    // An Escape, tab switch or unmount can overtake a slow full-screen transition.
    if (!showing.value || attempt !== current) {
      if (!showing.value && document.fullscreenElement === document.documentElement) await document.exitFullscreen();
      return;
    }
    ownsScreen = document.fullscreenElement === document.documentElement;
    windowOnly.value = !ownsScreen;
  } catch {
    if (attempt === current) windowOnly.value = true;
  }
}
function close() {
  attempt++;
  showing.value = false;
  if (ownsScreen && document.fullscreenElement === document.documentElement) void document.exitFullscreen().catch(() => {});
  ownsScreen = false;
}
function changed() {
  if (ownsScreen && !document.fullscreenElement) close();
}
watch(
  () => props.visible,
  (visible) => {
    if (!visible) close();
  },
);
onMounted(() => document.addEventListener('fullscreenchange', changed));
onBeforeUnmount(() => {
  document.removeEventListener('fullscreenchange', changed);
  close();
});
</script>

<template>
  <div class="care-card">
    <div class="care-actions">
      <AppIcon name="desktop" :size="22" />
      <h3 class="grow">Darken this display</h3>
      <button class="btn primary" type="button" data-testid="sc-screen-start" :disabled="!visible" @click="darken">
        <AppIcon name="brush" :size="16" />Start screen cleaning
      </button>
    </div>
    <p>Use a dark background to see dust and marks. Choose Exit or press Escape to return.</p>
    <p class="hint">Only this display changes. Other apps, your keyboard and touch controls stay active.</p>
    <Teleport to="body">
      <ModalDialog v-if="showing" title="Screen cleaning" class="screen-cleaning" @close="close">
        <button type="button" class="btn" autofocus data-testid="sc-screen-exit" @click="close">
          <AppIcon name="close" :size="18" />Exit · Esc
        </button>
        <p v-if="windowOnly">Full screen unavailable. Only this window is dark.</p>
      </ModalDialog>
    </Teleport>
  </div>
</template>

<style scoped>
.screen-cleaning {
  padding: 0;
  background: black;
  z-index: 200;
}
.screen-cleaning :deep(.dialog) {
  width: 100%;
  height: 100%;
  border-radius: 0;
  box-shadow: none;
  background: black;
  color: #e4ece8;
  align-content: end;
  justify-items: center;
  text-align: center;
}
.screen-cleaning :deep(h2) {
  font-size: 14px;
  font-weight: 400;
}
.screen-cleaning .btn {
  background: #151b19;
  color: white;
  border: 1px solid #aeb8b2;
}
.screen-cleaning .btn:focus-visible {
  outline-color: #4ed98a;
}
.screen-cleaning p {
  font-size: 13px;
}
</style>
