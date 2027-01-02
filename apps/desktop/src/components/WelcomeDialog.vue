<script setup lang="ts">
import photo from '@/assets/system-care/photo.webp';
import page from '@/assets/system-care/document.webp';
import video from '@/assets/system-care/video.webp';
import ModalDialog from './ModalDialog.vue';

const emit = defineEmits<{ close: [] }>();
</script>
<template>
  <ModalDialog title="Welcome to QuireHut" @close="emit('close')">
    <!-- The same scene as in the setup of the other systems. It rests after two seconds. -->
    <div class="welcome-scene" aria-hidden="true">
      <i class="sun" />
      <svg class="hills" viewBox="0 0 396 90" preserveAspectRatio="none">
        <path fill="#9fd1b9" d="M0 22Q100-6 200 14T396 8V90H0Z" />
      </svg>
      <img class="file page" :src="page" alt="" />
      <img class="file video" :src="video" alt="" />
      <img class="file photo" :src="photo" alt="" />
      <svg class="hills" viewBox="0 0 396 90" preserveAspectRatio="none">
        <path fill="#459a7b" d="M0 48Q100 62 200 48T396 40V90H0Z" />
        <path fill="#14643f" d="M0 70Q110 54 220 68T396 66V90H0Z" />
      </svg>
      <!-- The parts of app.svg, without its white ground. -->
      <svg class="hut" viewBox="194 148 946 984">
        <g class="part" style="--x: -420px; --y: -260px; --wait: 150ms">
          <path fill="#0D5C36" d="M214 467 624 168V405L483 508Q427 550 427 624H214Z" />
          <path fill="#4ED98A" opacity=".24" d="M214 467 489 266Q427 324 427 410V467Z" />
        </g>
        <g class="part" style="--x: 420px; --y: -260px; --wait: 260ms">
          <path fill="#4ED98A" d="M656 168 1066 467V624H853Q853 550 797 508L656 405Z" />
          <path fill="white" opacity=".24" d="M1066 467 791 266Q853 324 853 410V467Z" />
        </g>
        <g class="part" style="--x: -420px; --y: 300px; --wait: 370ms">
          <path fill="#1B263B" d="M214 656H427V874H624V1088H379A165 165 0 0 1 214 923Z" />
          <path fill="white" opacity=".08" d="M214 727Q232 874 379 874H624V1088H379A165 165 0 0 1 214 923Z" />
        </g>
        <g class="part" style="--x: 440px; --y: 340px; --wait: 480ms">
          <path fill="#C77400" d="M656 874H815L878 1022Q766 1088 656 1088Z" />
          <path fill="#F09A00" d="M582 742H744Q808 742 853 804V656H1066Q1066 807 968 936L1120 1112H956Q899 1112 863 1068Z" />
        </g>
      </svg>
    </div>
    <p>One free app for everyday files. Your files stay on your computer unless you choose to send them.</p>
    <div class="actions">
      <button type="button" class="btn primary" autofocus @click="emit('close')">Get started</button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.welcome-scene {
  position: relative;
  height: 250px;
  overflow: hidden;
  border-radius: var(--r);
  background: radial-gradient(circle at 50% 35%, #fff, transparent 60%), linear-gradient(#fbfbf3, #c3e8d6);
}
.welcome-scene > * {
  position: absolute;
}
.hills {
  inset: auto 0 0;
  width: 100%;
  height: 90px;
}
.sun {
  left: 66%;
  bottom: 62px;
  width: 52px;
  height: 52px;
  border-radius: 50%;
  background: #ffd27d;
  box-shadow: 0 0 44px 14px rgb(255 207 112 / 0.45);
  animation: rise 1.5s cubic-bezier(0.2, 0.8, 0.3, 1) both;
}
.hut {
  left: calc(50% - 60px);
  top: 20px;
  width: 120px;
  height: 125px;
  overflow: visible;
  filter: drop-shadow(0 3px 4px rgb(18 60 44 / 0.22));
}
.part {
  animation: join 750ms cubic-bezier(0.2, 1.2, 0.4, 1) var(--wait) both;
}
.file {
  bottom: 38px;
  height: 54px;
  filter: drop-shadow(0 3px 3px rgb(18 60 44 / 0.25));
  animation: rise 900ms cubic-bezier(0.2, 1.25, 0.4, 1) both;
}
.page {
  left: calc(50% - 88px);
  animation-delay: 900ms;
}
.video {
  left: calc(50% + 32px);
  height: 48px;
  animation-delay: 1040ms;
}
.photo {
  left: calc(50% - 32px);
  height: 62px;
  animation-delay: 1180ms;
}
@keyframes join {
  from {
    transform: translate(var(--x), var(--y));
    opacity: 0;
  }
}
@keyframes rise {
  from {
    transform: translateY(80px);
    opacity: 0;
  }
}
/* The general rule for less motion keeps the delays, and the parts would appear one by one. */
:global(:root[data-motion='reduced'] .welcome-scene *) {
  animation: none !important;
}
@media (prefers-reduced-motion: reduce) {
  :global(:root:not([data-motion='full']) .welcome-scene *) {
    animation: none !important;
  }
}
</style>
