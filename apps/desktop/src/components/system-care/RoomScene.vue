<script setup lang="ts">
import { computed, useId } from 'vue';
import CareIcon from './CareIcon.vue';
import { rooms, type Room, type Hero } from '@/lib/system-care/scenes';

const props = defineProps<{ room: Room; info: Hero; disabled?: boolean; loading?: boolean }>();
defineEmits<{ open: [task: string] }>();

const uid = useId();
const fill = (name: string) => `url(#${uid}-${name})`;

const icons = import.meta.glob<string>('../../assets/system-care/*.png', { eager: true, import: 'default' });
const iconName = computed(() => rooms[props.room][1]);
const iconMask = computed(() => {
  const src = icons['../../assets/system-care/' + iconName.value + '.png'];
  return src ? `url("${src}")` : 'none';
});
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
    <div class="figure" :class="['is-' + room, { 'is-loading': loading }]">
      <div :key="room" class="icon-frame" :style="{ '--icon-mask': iconMask }">
        <CareIcon :name="iconName" />
        <!-- Inner animated light layers masked strictly to the icon's own pixels (nothing outside the icon). -->
        <svg class="icon-inner" viewBox="0 0 100 100" aria-hidden="true" focusable="false">
          <defs>
            <radialGradient :id="uid + '-spark-glow'">
              <stop offset="0%" stop-color="#fff" stop-opacity="0.95" />
              <stop offset="48%" stop-color="#fff4b8" stop-opacity="0.45" />
              <stop offset="100%" stop-color="#fff4b8" stop-opacity="0" />
            </radialGradient>
            <radialGradient :id="uid + '-soft-glow'">
              <stop offset="0%" stop-color="#fff" stop-opacity="0.72" />
              <stop offset="60%" stop-color="#fff" stop-opacity="0.2" />
              <stop offset="100%" stop-color="#fff" stop-opacity="0" />
            </radialGradient>
            <linearGradient :id="uid + '-beam-v'" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stop-color="#fff" stop-opacity="0" />
              <stop offset="50%" stop-color="#fff" stop-opacity="0.65" />
              <stop offset="100%" stop-color="#fff" stop-opacity="0" />
            </linearGradient>
            <linearGradient :id="uid + '-beam-d'" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" stop-color="#fff" stop-opacity="0" />
              <stop offset="50%" stop-color="#fff" stop-opacity="0.6" />
              <stop offset="100%" stop-color="#fff" stop-opacity="0" />
            </linearGradient>
          </defs>

          <!-- Overview: sequential ripple down the 6 stacked colour layers + top roof highlight -->
          <g v-if="room === 'overview'" class="in-overview">
            <path class="ov-roof" d="M25 40 50 18 75 40 60 40 50 31 40 40Z" :fill="fill('soft-glow')" />
            <path
              v-for="(y, i) in [52, 60, 68, 76, 84, 91]"
              :key="y"
              class="ov-layer"
              :style="{ '--i': i }"
              :d="`M10 ${y - 12} Q50 ${y + 14} 90 ${y - 12}`"
              fill="none"
              stroke="white"
              stroke-width="3.2"
              stroke-linecap="round"
            />
          </g>

          <!-- Clean up: the 3 yellow sparkles twinkle inside the icon + polish gleam along the bristles -->
          <g v-else-if="room === 'cleanup'" class="in-cleanup">
            <circle class="cl-spark" style="--i: 0" cx="37" cy="24" r="11" :fill="fill('spark-glow')" />
            <circle class="cl-spark" style="--i: 1" cx="18" cy="39" r="13" :fill="fill('spark-glow')" />
            <circle class="cl-spark" style="--i: 2" cx="65" cy="93" r="11" :fill="fill('spark-glow')" />
            <rect class="cl-sweep" x="14" y="48" width="56" height="22" rx="10" :fill="fill('beam-d')" />
          </g>

          <!-- Space: the 5 inner 3D storage blocks illuminate sequentially inside the glass cube -->
          <g v-else-if="room === 'storage'" class="in-storage">
            <ellipse class="st-block" style="--i: 0" cx="33" cy="27" rx="18" ry="11" :fill="fill('soft-glow')" />
            <ellipse class="st-block" style="--i: 1" cx="32" cy="61" rx="19" ry="22" :fill="fill('soft-glow')" />
            <ellipse class="st-block" style="--i: 2" cx="53" cy="47" rx="11" ry="12" :fill="fill('soft-glow')" />
            <ellipse class="st-block" style="--i: 3" cx="74" cy="42" rx="15" ry="18" :fill="fill('soft-glow')" />
            <ellipse class="st-block" style="--i: 4" cx="66" cy="76" rx="20" ry="16" :fill="fill('soft-glow')" />
          </g>

          <!-- Apps: live equalizer bars, play highlight, check gleam & 3-dot ripple inside the 4 tiles -->
          <g v-else-if="room === 'apps'" class="in-apps">
            <rect class="ap-bar" style="--i: 0" x="23" y="29" width="6" height="12" rx="3" fill="white" />
            <rect class="ap-bar" style="--i: 1" x="31" y="21" width="6" height="20" rx="3" fill="white" />
            <rect class="ap-bar" style="--i: 2" x="39" y="25" width="6" height="16" rx="3" fill="white" />
            <circle class="ap-tile" style="--i: 1" cx="74" cy="26" r="18" :fill="fill('soft-glow')" />
            <circle class="ap-tile" style="--i: 2" cx="30" cy="74" r="18" :fill="fill('soft-glow')" />
            <circle class="ap-dot" style="--i: 0" cx="67" cy="71" r="4.5" fill="white" />
            <circle class="ap-dot" style="--i: 1" cx="74" cy="71" r="4.5" fill="white" />
            <circle class="ap-dot" style="--i: 2" cx="81" cy="71" r="4.5" fill="white" />
          </g>

          <!-- Speed: live trace along the green -> yellow -> red gauge arcs + center cap pulse -->
          <g v-else-if="room === 'performance'" class="in-performance">
            <path
              class="sp-arc"
              d="M31 72 A30 33 0 0 1 39 33 A28 28 0 0 1 70 25 A28 33 0 0 1 82 65"
              fill="none"
              stroke="white"
              stroke-width="8"
              stroke-linecap="round"
              pathLength="100"
            />
            <circle class="sp-hub" cx="59" cy="56" r="9" :fill="fill('spark-glow')" />
          </g>

          <!-- Privacy: protective inner shield scanline + calm pulse on the center padlock -->
          <g v-else-if="room === 'privacy'" class="in-privacy">
            <rect class="pr-scan" x="22" y="14" width="62" height="16" :fill="fill('beam-v')" />
            <circle class="pr-lock" cx="58" cy="59" r="18" :fill="fill('spark-glow')" />
          </g>

          <!-- Fix it: luminous highlight gliding continuously around the circular lifebuoy ring -->
          <g v-else-if="room === 'maintenance'" class="in-maintenance">
            <ellipse
              class="fx-ring"
              cx="51"
              cy="51"
              rx="31"
              ry="34"
              fill="none"
              stroke="white"
              stroke-width="11"
              stroke-linecap="round"
              pathLength="100"
            />
            <ellipse
              class="fx-rope"
              cx="51"
              cy="51"
              rx="42"
              ry="45"
              fill="none"
              stroke="#fff2b3"
              stroke-width="4"
              stroke-linecap="round"
              pathLength="100"
            />
          </g>

          <!-- Safety Net: recovery light flowing along the circular arrow + 3 restored document lines -->
          <g v-else class="in-safety">
            <path
              class="sf-arrow"
              d="M31 79 A37 37 0 1 0 33 17"
              fill="none"
              stroke="white"
              stroke-width="12"
              stroke-linecap="round"
              pathLength="100"
            />
            <rect class="sf-line" style="--i: 0" x="41" y="44" width="18" height="4" rx="2" fill="white" />
            <rect class="sf-line" style="--i: 1" x="42" y="52" width="17" height="4" rx="2" fill="white" />
            <rect class="sf-line" style="--i: 2" x="42" y="60" width="10" height="4" rx="2" fill="white" />
          </g>
        </svg>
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
}
/* Grounded base shadow stays steady — motion lives strictly inside the icon. */
.figure::before {
  content: '';
  position: absolute;
  inset: auto 10% -9% 10%;
  height: 13%;
  background: radial-gradient(ellipse, #0005, transparent 70%);
  filter: blur(8px);
}
.icon-frame {
  position: relative;
  width: min(100%, 75cqh, 590px);
  aspect-ratio: 1;
}
.icon-frame :deep(img) {
  width: 100%;
  height: 100%;
  filter: drop-shadow(0 20px 14px #0001);
}
.icon-inner {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
  mix-blend-mode: screen;
  mask-image: var(--icon-mask);
  -webkit-mask-image: var(--icon-mask);
  mask-size: contain;
  -webkit-mask-size: contain;
  mask-repeat: no-repeat;
  -webkit-mask-repeat: no-repeat;
  mask-position: center;
  -webkit-mask-position: center;
}

/* Overview: stacked layers ripple & top house emblem gleam */
.ov-roof {
  opacity: 0;
  animation: in-pulse 3.8s ease-in-out infinite;
}
.ov-layer {
  opacity: 0;
  animation: in-wave 4.2s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.32s);
}

/* Clean up: inner yellow sparkles twinkle + bristle gleam */
.cl-spark {
  opacity: 0;
  transform-box: fill-box;
  transform-origin: center;
  animation: in-twinkle 3s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.85s);
}
.cl-sweep {
  opacity: 0;
  transform-box: fill-box;
  transform-origin: center;
  animation: in-bristle-gleam 3.6s ease-in-out infinite;
}

/* Space: sequential highlight of the 5 blocks inside the glass cube */
.st-block {
  opacity: 0;
  animation: in-wave 4.5s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.72s);
}

/* Apps: equalizer bars, tiles and 3-dot loader pulse inside each quadrant */
.ap-bar {
  opacity: 0;
  transform-box: fill-box;
  transform-origin: bottom center;
  animation: in-eq 2.2s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.28s);
}
.ap-tile {
  opacity: 0;
  animation: in-wave 4.4s ease-in-out infinite;
  animation-delay: calc(var(--i) * 1.1s);
}
.ap-dot {
  opacity: 0;
  animation: in-wave 1.8s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.24s);
}

/* Speed: glowing arc sweeps across green -> yellow -> red gauge track */
.sp-arc {
  stroke-dasharray: 26 74;
  stroke-dashoffset: 100;
  opacity: 0.72;
  filter: blur(2.2px);
  animation: in-arc-sweep 3.2s ease-in-out infinite;
}
.sp-hub {
  opacity: 0;
  animation: in-pulse 3.2s ease-in-out infinite;
}

/* Privacy: vertical shield scan + calm padlock pulse */
.pr-scan {
  opacity: 0;
  filter: blur(2px);
  animation: in-shield-scan 4.2s ease-in-out infinite;
}
.pr-lock {
  opacity: 0;
  animation: in-pulse 4.2s ease-in-out 1.4s infinite;
}

/* Fix it: rotating highlight around the lifebuoy ring & rope */
.fx-ring {
  stroke-dasharray: 22 78;
  opacity: 0.58;
  filter: blur(2.5px);
  animation: in-orbit 5.2s linear infinite;
}
.fx-rope {
  stroke-dasharray: 16 84;
  opacity: 0.72;
  filter: blur(1.2px);
  animation: in-orbit-rev 6.4s linear infinite;
}

/* Safety Net: recovery arrow flow + 3 document lines lighting up in order */
.sf-arrow {
  stroke-dasharray: 28 72;
  opacity: 0.65;
  filter: blur(2.4px);
  animation: in-orbit 3.4s linear infinite;
}
.sf-line {
  opacity: 0;
  animation: in-wave 3.4s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.4s);
}

/* Faster active cadence while Care Check is scanning. */
.figure.is-loading .icon-inner * {
  animation-duration: 1.8s !important;
}

@keyframes in-pulse {
  0%,
  100% {
    opacity: 0.08;
  }
  45% {
    opacity: 0.72;
  }
}
@keyframes in-wave {
  0%,
  100% {
    opacity: 0;
  }
  26% {
    opacity: 0.68;
  }
  58% {
    opacity: 0;
  }
}
@keyframes in-twinkle {
  0%,
  100% {
    opacity: 0.05;
    transform: scale(0.78);
  }
  40% {
    opacity: 0.95;
    transform: scale(1.18);
  }
  75% {
    opacity: 0.1;
    transform: scale(0.85);
  }
}
@keyframes in-bristle-gleam {
  0%,
  20% {
    opacity: 0;
    transform: translate(-18px, -12px) rotate(32deg);
  }
  48% {
    opacity: 0.62;
  }
  78%,
  100% {
    opacity: 0;
    transform: translate(18px, 14px) rotate(32deg);
  }
}
@keyframes in-eq {
  0%,
  100% {
    opacity: 0.08;
    transform: scaleY(0.7);
  }
  45% {
    opacity: 0.78;
    transform: scaleY(1.15);
  }
}
@keyframes in-arc-sweep {
  0% {
    stroke-dashoffset: 100;
    opacity: 0.18;
  }
  45% {
    stroke-dashoffset: 14;
    opacity: 0.85;
  }
  100% {
    stroke-dashoffset: 100;
    opacity: 0.18;
  }
}
@keyframes in-shield-scan {
  0%,
  14% {
    transform: translateY(-4px);
    opacity: 0;
  }
  30% {
    opacity: 0.72;
  }
  74% {
    transform: translateY(62px);
    opacity: 0.62;
  }
  90%,
  100% {
    transform: translateY(72px);
    opacity: 0;
  }
}
@keyframes in-orbit {
  from {
    stroke-dashoffset: 100;
  }
  to {
    stroke-dashoffset: 0;
  }
}
@keyframes in-orbit-rev {
  from {
    stroke-dashoffset: 0;
  }
  to {
    stroke-dashoffset: 100;
  }
}

:global(:root[data-motion='reduced']) .icon-inner,
:global(:root[data-theme='contrast']) .icon-inner {
  display: none;
}
@media (prefers-reduced-motion: reduce) {
  .icon-inner {
    display: none;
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
