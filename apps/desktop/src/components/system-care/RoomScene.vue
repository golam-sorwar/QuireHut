<script setup lang="ts">
import { computed, ref } from 'vue';
import CareIcon from './CareIcon.vue';
import { rooms, type Room, type Hero } from '@/lib/system-care/scenes';

const props = defineProps<{ room: Room; info: Hero; disabled?: boolean; loading?: boolean }>();
defineEmits<{ open: [task: string] }>();

const icons = import.meta.glob<string>('../../assets/system-care/*.png', { eager: true, import: 'default' });
const iconName = computed(() => rooms[props.room][1]);
const iconMask = computed(() => {
  const src = icons['../../assets/system-care/' + iconName.value + '.png'];
  return src ? `url("${src}")` : 'none';
});

const tiltX = ref(0);
const tiltY = ref(0);
const hovering = ref(false);

function motionReduced(): boolean {
  if (typeof window === 'undefined') return true;
  if (document.documentElement.dataset.motion === 'reduced') return true;
  return window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
}

function onPointerMove(event: PointerEvent) {
  if (event.pointerType === 'touch' || motionReduced()) return;
  const host = event.currentTarget as HTMLElement | null;
  if (!host) return;
  const rect = host.getBoundingClientRect();
  if (!rect.width || !rect.height) return;
  const nx = ((event.clientX - rect.left) / rect.width - 0.5) * 2;
  const ny = ((event.clientY - rect.top) / rect.height - 0.5) * 2;
  tiltX.value = Math.max(-1, Math.min(1, nx)) * 6.5;
  tiltY.value = Math.max(-1, Math.min(1, -ny)) * 6.5;
  hovering.value = true;
}

function onPointerLeave() {
  tiltX.value = 0;
  tiltY.value = 0;
  hovering.value = false;
}

const figureStyle = computed(() => ({
  '--icon-mask': iconMask.value,
  '--tilt-x': `${tiltX.value.toFixed(2)}deg`,
  '--tilt-y': `${tiltY.value.toFixed(2)}deg`,
  '--glow-x': `${(50 + tiltX.value * 2.4).toFixed(1)}%`,
  '--glow-y': `${(46 - tiltY.value * 2.4).toFixed(1)}%`,
}));
</script>
<template>
  <div class="room-scene" :data-testid="room === 'overview' ? 'sc-care-welcome' : 'sc-room-' + room">
    <div class="words">
      <h2 tabindex="-1">{{ loading ? 'Checking ' + rooms[room][0] + '…' : info.title }}</h2>
      <p>{{ info.subtitle }}</p>
      <div class="facts">
        <component
          :is="task ? 'button' : 'div'"
          v-for="[icon, title, value, task] in info.facts"
          :key="title"
          class="fact"
          :disabled="task ? disabled : undefined"
          @click="task && $emit('open', task)"
        >
          <CareIcon :name="icon" /><span
            ><strong>{{ title }}</strong
            >{{ value }}</span
          >
        </component>
      </div>
      <button
        class="scene-cta"
        :disabled="disabled"
        :data-testid="room === 'overview' ? 'sc-start-check' : 'sc-primary-' + room"
        @click="$emit('open', info.task)"
      >
        {{ info.cta }}
      </button>
    </div>
    <div
      class="figure"
      :class="['is-' + room, { 'is-loading': loading, 'is-hovering': hovering }]"
      :style="figureStyle"
      @pointermove="onPointerMove"
      @pointerleave="onPointerLeave"
    >
      <span class="figure-aura" aria-hidden="true" />
      <div :key="room" class="figure-stage">
        <div class="figure-body">
          <CareIcon :name="iconName" />
          <span class="figure-sheen" aria-hidden="true" />
        </div>
      </div>
    </div>
  </div>
</template>
<style scoped>
.room-scene {
  display: grid;
  grid-template-columns: minmax(0, 46fr) minmax(0, 54fr);
  height: 100%;
  min-height: min-content;
  align-items: center;
  padding: clamp(12px, 2cqh, 32px) 2cqw clamp(16px, 4cqh, 54px) 5cqw;
  gap: 1cqw;
}
.words {
  justify-self: end;
  width: min(100%, 690px);
}
h2 {
  font: 680 clamp(36px, min(5.05cqw, 7.15cqh), 68px)/1.01 var(--display);
  letter-spacing: -0.05em;
  max-width: 16ch;
  text-wrap: balance;
  overflow-wrap: anywhere;
}
p {
  font-size: clamp(16px, 1.55cqw, 21px);
  line-height: 1.45;
  max-width: 36ch;
  margin-top: 1.8cqh;
  text-wrap: pretty;
}
.facts {
  display: grid;
  gap: clamp(5px, 1.3cqh, 16px);
  margin: clamp(16px, 3.8cqh, 44px) 0;
}
.fact {
  display: flex;
  width: fit-content;
  align-items: center;
  gap: clamp(12px, 1.5cqw, 22px);
  font-size: clamp(13px, 1.15cqw, 17px);
  text-align: left;
  color: white;
  line-height: 1.28;
  padding: 2px 6px;
  border-radius: 16px;
  margin-left: -6px;
}
button.fact:hover {
  background: #ffffff1a;
}
.fact strong {
  display: block;
  font: 600 clamp(15px, 1.35cqw, 20px)/1.25 var(--display);
  margin-bottom: 2px;
}
.fact img {
  width: clamp(36px, min(4.8cqw, 6.7cqh), 62px);
}
.figure {
  position: relative;
  display: grid;
  justify-items: center;
  align-items: center;
  perspective: 920px;
}
.figure-aura {
  position: absolute;
  width: min(74%, 56cqh, 430px);
  aspect-ratio: 1;
  border-radius: 50%;
  pointer-events: none;
  background: radial-gradient(
    circle at var(--glow-x, 50%) var(--glow-y, 46%),
    color-mix(in srgb, var(--light, #4ed98a) 44%, white 18%),
    color-mix(in srgb, var(--light, #4ed98a) 16%, transparent) 52%,
    transparent 74%
  );
  filter: blur(22px);
  opacity: 0.62;
  will-change: transform, opacity;
  animation: care-aura-pulse 6.4s ease-in-out infinite alternate;
}
.figure-stage {
  position: relative;
  width: min(100%, 75cqh, 590px);
  transform-style: preserve-3d;
  transform: rotateX(var(--tilt-y, 0deg)) rotateY(var(--tilt-x, 0deg));
  transition: transform 280ms cubic-bezier(0.22, 0.72, 0.28, 1);
  animation: care-stage-arrive 380ms cubic-bezier(0.22, 0.72, 0.28, 1) backwards;
}
.figure.is-hovering .figure-stage {
  transition-duration: 90ms;
}
.figure-body {
  position: relative;
  width: 100%;
  will-change: transform;
  animation: care-icon-breathe 5.8s ease-in-out infinite;
}
.figure-body :deep(img) {
  width: 100%;
  height: auto;
  filter: drop-shadow(0 22px 18px rgb(0 0 0 / 0.18));
}
/* Specular glass light & scan sweep clipped strictly to the icon silhouette (no external box). */
.figure-sheen {
  position: absolute;
  inset: 0;
  pointer-events: none;
  mask-image: var(--icon-mask);
  -webkit-mask-image: var(--icon-mask);
  mask-size: contain;
  -webkit-mask-size: contain;
  mask-repeat: no-repeat;
  -webkit-mask-repeat: no-repeat;
  mask-position: center;
  -webkit-mask-position: center;
  overflow: hidden;
  mix-blend-mode: screen;
}
.figure-sheen::before {
  content: '';
  position: absolute;
  inset: -35%;
  background: linear-gradient(
    118deg,
    transparent 34%,
    rgb(255 255 255 / 0.08) 44%,
    rgb(255 255 255 / 0.42) 50%,
    rgb(255 255 255 / 0.08) 56%,
    transparent 66%
  );
  will-change: transform, opacity;
  animation: care-sheen-sweep 5.6s cubic-bezier(0.4, 0, 0.2, 1) infinite;
}
/* Ground shadow synced with the icon's subtle levitation. */
.figure::before {
  content: '';
  position: absolute;
  inset: auto 12% -9% 12%;
  height: 13%;
  background: radial-gradient(ellipse, rgb(0 0 0 / 0.34), transparent 70%);
  filter: blur(8px);
  will-change: transform, opacity;
  animation: care-shadow-sync 5.8s ease-in-out infinite;
}

/* Room-specific in-place surface & depth rhythms (same icons, zero external clutter). */
.figure.is-cleanup .figure-body {
  animation-name: care-icon-polish;
  animation-duration: 5.2s;
}
.figure.is-cleanup .figure-sheen::before {
  animation-duration: 4.4s;
}
.figure.is-storage .figure-sheen::before,
.figure.is-privacy .figure-sheen::before {
  inset: -15% 0;
  background: linear-gradient(
    180deg,
    transparent 36%,
    color-mix(in srgb, var(--light, #9270f4) 22%, white 40%) 48%,
    rgb(255 255 255 / 0.5) 50%,
    color-mix(in srgb, var(--light, #9270f4) 22%, white 40%) 52%,
    transparent 64%
  );
  animation: care-scan-y 5.2s ease-in-out infinite;
}
.figure.is-apps .figure-body {
  animation-name: care-icon-sway;
  animation-duration: 6s;
}
.figure.is-performance .figure-body {
  animation-name: care-icon-pulse;
  animation-duration: 4.2s;
}
.figure.is-performance .figure-sheen::before {
  animation-duration: 3.8s;
}
.figure.is-maintenance .figure-body {
  animation-name: care-icon-sway;
  animation-duration: 6.4s;
}
.figure.is-safety .figure-body {
  animation-duration: 6.8s;
}
.figure.is-safety .figure-aura {
  opacity: 0.72;
  animation-duration: 5s;
}
.figure.is-loading .figure-sheen::before {
  animation-duration: 2s;
}
.figure.is-loading .figure-aura {
  animation-duration: 2.2s;
  opacity: 0.82;
}

@keyframes care-stage-arrive {
  from {
    opacity: 0;
    transform: translate3d(0, 5%, 0) scale(0.93) rotate(-3deg);
  }
  60% {
    opacity: 1;
    transform: translate3d(0, -1.5%, 0) scale(1.015) rotate(0.8deg);
  }
  to {
    opacity: 1;
    transform: rotateX(var(--tilt-y, 0deg)) rotateY(var(--tilt-x, 0deg));
  }
}
@keyframes care-icon-breathe {
  0%,
  100% {
    transform: translate3d(0, 0, 0) rotate(0deg);
  }
  50% {
    transform: translate3d(0, -8px, 0) rotate(0.8deg);
  }
}
@keyframes care-icon-polish {
  0%,
  100% {
    transform: translate3d(0, 0, 0) rotate(0deg);
  }
  35% {
    transform: translate3d(-4px, -7px, 0) rotate(-1.8deg);
  }
  70% {
    transform: translate3d(4px, -4px, 0) rotate(1.4deg);
  }
}
@keyframes care-icon-sway {
  0%,
  100% {
    transform: translate3d(0, 0, 0) rotate(-1deg);
  }
  50% {
    transform: translate3d(0, -6px, 0) rotate(1.4deg);
  }
}
@keyframes care-icon-pulse {
  0%,
  100% {
    transform: translate3d(0, 0, 0) scale(1);
  }
  45% {
    transform: translate3d(0, -6px, 0) scale(1.022);
  }
}
@keyframes care-shadow-sync {
  0%,
  100% {
    transform: scale(1);
    opacity: 0.9;
  }
  50% {
    transform: scale(0.9);
    opacity: 0.62;
  }
}
@keyframes care-aura-pulse {
  0% {
    transform: scale(0.94);
    opacity: 0.48;
  }
  100% {
    transform: scale(1.05);
    opacity: 0.72;
  }
}
@keyframes care-sheen-sweep {
  0%,
  18% {
    transform: translate3d(-110%, -20%, 0);
    opacity: 0;
  }
  32% {
    opacity: 0.9;
  }
  58% {
    transform: translate3d(110%, 20%, 0);
    opacity: 0;
  }
  100% {
    transform: translate3d(110%, 20%, 0);
    opacity: 0;
  }
}
@keyframes care-scan-y {
  0%,
  16% {
    transform: translate3d(0, -85%, 0);
    opacity: 0;
  }
  30% {
    opacity: 0.85;
  }
  62% {
    transform: translate3d(0, 85%, 0);
    opacity: 0;
  }
  100% {
    transform: translate3d(0, 85%, 0);
    opacity: 0;
  }
}

:global(:root[data-motion='reduced']) .figure-stage,
:global(:root[data-motion='reduced']) .figure-body,
:global(:root[data-motion='reduced']) .figure-aura,
:global(:root[data-motion='reduced']) .figure-sheen::before,
:global(:root[data-motion='reduced']) .figure::before {
  animation: none !important;
  transition: none !important;
}
:global(:root[data-theme='contrast']) .figure-aura,
:global(:root[data-theme='contrast']) .figure-sheen {
  display: none;
}
@media (prefers-reduced-motion: reduce) {
  .figure-stage,
  .figure-body,
  .figure-aura,
  .figure-sheen::before,
  .figure::before {
    animation: none !important;
    transition: none !important;
  }
}
@container (max-width:680px) {
  .room-scene {
    grid-template-columns: 60fr 40fr;
    padding-left: 3cqw;
  }
  .fact {
    font-size: 13px;
  }
  .fact img {
    width: 34px;
  }
}
</style>
