<script setup lang="ts">
import { computed, useId } from 'vue';
import CareIcon from './CareIcon.vue';
import { rooms, type Room, type Hero } from '@/lib/system-care/scenes';

const props = defineProps<{ room: Room; info: Hero; disabled?: boolean; loading?: boolean }>();
defineEmits<{ open: [task: string] }>();

const uid = useId();
const refId = (name: string) => `url(#${uid}-${name})`;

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
            <radialGradient :id="uid + '-spark'">
              <stop offset="0%" stop-color="#ffffff" stop-opacity="0.98" />
              <stop offset="55%" stop-color="#fff4b0" stop-opacity="0.58" />
              <stop offset="100%" stop-color="#fff4b0" stop-opacity="0" />
            </radialGradient>
            <linearGradient :id="uid + '-sheen-v'" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stop-color="#ffffff" stop-opacity="0" />
              <stop offset="50%" stop-color="#ffffff" stop-opacity="0.72" />
              <stop offset="100%" stop-color="#ffffff" stop-opacity="0" />
            </linearGradient>
            <linearGradient :id="uid + '-sheen-d'" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" stop-color="#ffffff" stop-opacity="0" />
              <stop offset="50%" stop-color="#ffffff" stop-opacity="0.68" />
              <stop offset="100%" stop-color="#ffffff" stop-opacity="0" />
            </linearGradient>
            <linearGradient :id="uid + '-block-fill'" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" stop-color="#ffffff" stop-opacity="0.62" />
              <stop offset="100%" stop-color="#a8f0ff" stop-opacity="0.22" />
            </linearGradient>
            <linearGradient :id="uid + '-white-block'" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" stop-color="#7ce4ff" stop-opacity="0.46" />
              <stop offset="100%" stop-color="#48b8ff" stop-opacity="0.14" />
            </linearGradient>
            <clipPath :id="uid + '-bristles'">
              <path d="M33.5 46.5 L64 68.8 L57 85 L20 58.5 Z" />
            </clipPath>
            <clipPath :id="uid + '-shield-inner'">
              <path d="M26.5 30 Q41 25.5 55.5 18.5 Q69 24 82 27.5 C81.5 53 74 74 55.5 86 C37 74.5 28 54 26.5 30 Z" />
            </clipPath>
            <clipPath :id="uid + '-bar-0'">
              <rect x="23.6" y="30.4" width="5.0" height="10.4" rx="2.4" />
            </clipPath>
            <clipPath :id="uid + '-bar-1'">
              <rect x="31.2" y="21.8" width="5.1" height="18.4" rx="2.4" />
            </clipPath>
            <clipPath :id="uid + '-bar-2'">
              <rect x="38.8" y="25.2" width="4.9" height="14.2" rx="2.4" />
            </clipPath>
          </defs>

          <!-- Overview: sequential chevron ripple down the 6 stacked colour layers + roof emblem trace -->
          <g v-if="room === 'overview'" class="in-overview">
            <path
              class="ov-roof-fill"
              d="M25.5 40.5 L26.5 25.5 L50 11.8 L73.5 25.5 L75 40.5 L59.5 40.5 L58.8 29.5 L50 23 L41.2 29.5 L40.5 40.5 Z"
              :fill="refId('block-fill')"
            />
            <path
              class="ov-roof-trace"
              d="M25.5 40.5 L26.5 25.5 L50 11.8 L73.5 25.5 L75 40.5 L59.5 40.5 L58.8 29.5 L50 23 L41.2 29.5 L40.5 40.5 Z"
              fill="none"
              stroke="#9effd3"
              stroke-width="2.1"
              stroke-linecap="round"
              stroke-linejoin="round"
              pathLength="100"
            />
            <path
              v-for="(d, i) in [
                'M5.5 34.5 L44.5 60.2 Q50 63.6 55.5 60.2 L94.5 34.5',
                'M6.5 41.2 L44.5 67.6 Q50 71.0 55.5 67.6 L93.5 41.2',
                'M7.5 48.0 L44.5 74.6 Q50 78.0 55.5 74.6 L92.5 48.0',
                'M8.5 54.8 L44.5 81.2 Q50 84.6 55.5 81.2 L91.5 54.8',
                'M9.5 61.5 L44.5 87.8 Q50 91.2 55.5 87.8 L90.5 61.5',
                'M10.5 68.2 L44.5 94.4 Q50 97.4 55.5 94.4 L89.5 68.2',
              ]"
              :key="i"
              class="ov-layer"
              :style="{ '--i': i }"
              :d="d"
              fill="none"
              stroke="#ffffff"
              stroke-width="3.2"
              stroke-linecap="round"
            />
          </g>

          <!-- Clean up: 3 exact X-sparkles twinkle + collar gleam + bristle sweep + handle glint -->
          <g v-else-if="room === 'cleanup'" class="in-cleanup">
            <g transform="translate(37.5 24.5) rotate(48)">
              <path
                class="cl-spark"
                style="--i: 0"
                d="M0 -6.6 L1.9 -1.9 L6.6 0 L1.9 1.9 L0 6.6 L-1.9 1.9 L-6.6 0 L-1.9 -1.9 Z"
                :fill="refId('spark')"
              />
            </g>
            <g transform="translate(18.0 38.8) rotate(46)">
              <path
                class="cl-spark"
                style="--i: 1"
                d="M0 -9.2 L2.5 -2.5 L9.2 0 L2.5 2.5 L0 9.2 L-2.5 2.5 L-9.2 0 L-2.5 -2.5 Z"
                :fill="refId('spark')"
              />
            </g>
            <g transform="translate(64.8 92.6) rotate(47)">
              <path
                class="cl-spark"
                style="--i: 2"
                d="M0 -6.8 L2.0 -2.0 L6.8 0 L2.0 2.0 L0 6.8 L-2.0 2.0 L-6.8 0 L-2.0 -2.0 Z"
                :fill="refId('spark')"
              />
            </g>
            <g :clip-path="refId('bristles')">
              <rect class="cl-sweep" x="26" y="42" width="16" height="54" :fill="refId('sheen-d')" />
            </g>
            <path
              class="cl-collar"
              d="M35.5 45 L64.5 66.5"
              fill="none"
              stroke="#fff3b8"
              stroke-width="2.6"
              stroke-linecap="round"
              pathLength="100"
            />
            <path
              class="cl-handle"
              d="M57.5 45.5 L82 11"
              fill="none"
              stroke="#d9ffea"
              stroke-width="3.6"
              stroke-linecap="round"
              pathLength="100"
            />
          </g>

          <!-- Space: the 5 inner 3D storage blocks illuminate sequentially with exact non-overlapping polygons -->
          <g v-else-if="room === 'storage'" class="in-storage">
            <path
              class="st-block"
              style="--i: 0"
              d="M14.5 22 L29.5 15.2 L52.2 17 L52.6 31 L39.8 39.8 L16.2 37 Z"
              :fill="refId('block-fill')"
            />
            <path
              class="st-block"
              style="--i: 1"
              d="M16 42 L39.8 41.8 L50.2 37.6 L50.2 42 L43.5 43.2 L43.5 57.5 L44.4 60.5 L44.4 80.5 L40.2 83.2 L18.8 78.8 Z"
              :fill="refId('block-fill')"
            />
            <path
              class="st-block"
              style="--i: 2"
              d="M44.6 43.8 L56.8 34.6 L60.4 35.2 L60 55.4 L55.8 57.8 L45 55.4 Z"
              :fill="refId('block-fill')"
            />
            <path
              class="st-block"
              style="--i: 3"
              d="M61 33 L75 23.8 L85.8 24.8 L85.8 50 L73 60.2 L61.4 58.2 Z"
              :fill="refId('block-fill')"
            />
            <path
              class="st-block st-block-light"
              style="--i: 4"
              d="M45.8 61.6 L59 59.4 L73 61.5 L85.8 56.2 L86.2 79 L74.2 89.6 L47.2 84.8 Z"
              :fill="refId('white-block')"
            />
          </g>

          <!-- Apps: equalizer levels inside the 3 bars, play outline trace, checkmark draw & 3-dot wave -->
          <g v-else-if="room === 'apps'" class="in-apps">
            <g :clip-path="refId('bar-0')">
              <rect class="ap-bar" style="--i: 0" x="23.6" y="30.4" width="5.0" height="10.4" fill="#63d8ff" />
            </g>
            <g :clip-path="refId('bar-1')">
              <rect class="ap-bar" style="--i: 1" x="31.2" y="21.8" width="5.1" height="18.4" fill="#63d8ff" />
            </g>
            <g :clip-path="refId('bar-2')">
              <rect class="ap-bar" style="--i: 2" x="38.8" y="25.2" width="4.9" height="14.2" fill="#63d8ff" />
            </g>
            <path
              class="ap-play"
              d="M69.8 18.2 L86.8 26.5 L69.8 37.6 Z"
              fill="none"
              stroke="#ffbd2e"
              stroke-width="2.6"
              stroke-linecap="round"
              stroke-linejoin="round"
              pathLength="100"
            />
            <path
              class="ap-check"
              d="M24.2 78.8 L31.2 84.6 L42.4 69.4"
              fill="none"
              stroke="#34e89a"
              stroke-width="4.4"
              stroke-linecap="round"
              stroke-linejoin="round"
              pathLength="100"
            />
            <circle class="ap-dot" style="--i: 0" cx="67.8" cy="71.8" r="3.4" fill="#b78cff" />
            <circle class="ap-dot" style="--i: 1" cx="75.0" cy="70.6" r="3.3" fill="#b78cff" />
            <circle class="ap-dot" style="--i: 2" cx="81.8" cy="69.5" r="3.2" fill="#b78cff" />
          </g>

          <!-- Speed: sequential glow across the 3 exact gauge arcs + needle pulse + hub cap glow -->
          <g v-else-if="room === 'performance'" class="in-performance">
            <path
              class="sp-arc sp-arc-0"
              d="M31.5 71.2 C25.8 57 27.5 41 38.2 31.2"
              fill="none"
              stroke="#b8ffd8"
              stroke-width="5.6"
              stroke-linecap="round"
              pathLength="100"
            />
            <path
              class="sp-arc sp-arc-1"
              d="M46.2 25.8 Q59 21.8 70.2 26.0"
              fill="none"
              stroke="#fff4b8"
              stroke-width="5.4"
              stroke-linecap="round"
              pathLength="100"
            />
            <path
              class="sp-arc sp-arc-2"
              d="M76.5 30.2 C84.5 38.5 85.8 52 81.2 64.2"
              fill="none"
              stroke="#ffd4c4"
              stroke-width="5.4"
              stroke-linecap="round"
              pathLength="100"
            />
            <path
              class="sp-needle"
              d="M58.8 54.8 L41.2 33.2"
              fill="none"
              stroke="#ffffff"
              stroke-width="2.8"
              stroke-linecap="round"
              pathLength="100"
            />
            <circle class="sp-hub" cx="61.4" cy="56.5" r="3.4" :fill="refId('spark')" />
          </g>

          <!-- Privacy: inner shield scanline & border glint + padlock shackle gleam + keyhole pulse -->
          <g v-else-if="room === 'privacy'" class="in-privacy">
            <g :clip-path="refId('shield-inner')">
              <rect class="pr-scan" x="24" y="16" width="60" height="16" :fill="refId('sheen-v')" />
            </g>
            <path
              class="pr-rim"
              d="M26.5 30 Q41 25.5 55.5 18.5 Q69 24 82 27.5 C81.5 53 74 74 55.5 86 C37 74.5 28 54 26.5 30 Z"
              fill="none"
              stroke="#ffffff"
              stroke-width="2.0"
              stroke-linecap="round"
              stroke-linejoin="round"
              pathLength="100"
            />
            <path
              class="pr-shackle"
              d="M50.5 52.8 L50.5 46.8 C50.5 36.2 65.0 36.2 65.0 46.8 L65.0 51.8"
              fill="none"
              stroke="#fff6c4"
              stroke-width="3.6"
              stroke-linecap="round"
              pathLength="100"
            />
            <g class="pr-keyhole">
              <circle cx="59.5" cy="62.6" r="2.5" fill="#9c7dff" />
              <path d="M59.5 64.5 L59.5 69.5" fill="none" stroke="#9c7dff" stroke-width="2.1" stroke-linecap="round" />
            </g>
          </g>

          <!-- Fix it: luminous highlight gliding around the lifebuoy tube midline + amber rope glint -->
          <g v-else-if="room === 'maintenance'" class="in-maintenance">
            <ellipse
              class="fx-ring"
              cx="52.6"
              cy="51.8"
              rx="29.0"
              ry="31.5"
              transform="rotate(6 52.6 51.8)"
              fill="none"
              stroke="#ffffff"
              stroke-width="14"
              stroke-linecap="round"
              pathLength="100"
            />
            <path
              class="fx-rope"
              d="M24 21.5 C34 11 45 5.5 56 5.2 C67 5 77 12.5 83.5 23 C89 32.5 92.5 41 91.8 49 C91 58.5 87 67 80.5 75 C71 86.5 58 95.5 46 95.8 C33 96 22 87 15 77 C9 68 7.5 58.5 9.5 48 C11.5 38 16 29.5 24 21.5 Z"
              fill="none"
              stroke="#fff4ba"
              stroke-width="3.4"
              stroke-linecap="round"
              pathLength="100"
            />
          </g>

          <!-- Safety Net: recovery flow along the circular arrow shaft + arrowhead pulse + 3 tilted document lines -->
          <g v-else class="in-safety">
            <path
              class="sf-arrow"
              d="M27.5 77 A35.5 38.2 0 1 0 27 22.5"
              fill="none"
              stroke="#d6ffec"
              stroke-width="11.5"
              stroke-linecap="round"
              pathLength="100"
            />
            <path class="sf-head" d="M11 13.5 L37.2 36.2 L14 49.8 C11.5 39 10.5 24 11 13.5 Z" :fill="refId('block-fill')" />
            <path
              class="sf-line"
              style="--i: 0"
              d="M42.5 45.3 L57.6 46.8"
              fill="none"
              stroke="#24e895"
              stroke-width="3.0"
              stroke-linecap="round"
              pathLength="100"
            />
            <path
              class="sf-line"
              style="--i: 1"
              d="M42.8 52.8 L57.8 54.4"
              fill="none"
              stroke="#24e895"
              stroke-width="3.0"
              stroke-linecap="round"
              pathLength="100"
            />
            <path
              class="sf-line"
              style="--i: 2"
              d="M43.0 60.4 L51.0 61.3"
              fill="none"
              stroke="#24e895"
              stroke-width="3.0"
              stroke-linecap="round"
              pathLength="100"
            />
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
  mask-image: var(--icon-mask);
  -webkit-mask-image: var(--icon-mask);
  mask-size: contain;
  -webkit-mask-size: contain;
  mask-repeat: no-repeat;
  -webkit-mask-repeat: no-repeat;
  mask-position: center;
  -webkit-mask-position: center;
}

/* Overview: stacked chevron ripple + roof emblem highlight */
.ov-roof-fill {
  opacity: 0;
  mix-blend-mode: screen;
  filter: blur(0.6px);
  animation: in-pulse 4.2s ease-in-out infinite;
}
.ov-roof-trace {
  stroke-dasharray: 28 72;
  opacity: 0.78;
  filter: blur(0.5px);
  animation: in-orbit 4.2s linear infinite;
}
.ov-layer {
  opacity: 0;
  mix-blend-mode: screen;
  filter: blur(0.9px);
  animation: in-wave 4.2s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.28s);
}

/* Clean up: 3 X-sparkles twinkle + bristle polish sweep + collar & handle gleam */
.cl-spark {
  opacity: 0;
  mix-blend-mode: screen;
  transform-box: fill-box;
  transform-origin: center;
  animation: in-twinkle 3.2s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.85s);
}
.cl-sweep {
  opacity: 0;
  mix-blend-mode: screen;
  transform-box: fill-box;
  transform-origin: center;
  animation: in-bristle-sweep 3.8s ease-in-out infinite;
}
.cl-collar {
  stroke-dasharray: 34 66;
  opacity: 0.72;
  mix-blend-mode: screen;
  filter: blur(0.8px);
  animation: in-trace 3.8s ease-in-out infinite;
}
.cl-handle {
  stroke-dasharray: 26 74;
  opacity: 0.56;
  mix-blend-mode: screen;
  filter: blur(1.4px);
  animation: in-trace 3.8s ease-in-out 0.9s infinite;
}

/* Space: sequential illumination of the 5 inner 3D storage blocks */
.st-block {
  opacity: 0;
  mix-blend-mode: screen;
  filter: blur(1.2px);
  animation: in-wave 4.6s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.76s);
}
.st-block-light {
  mix-blend-mode: normal;
}

/* Apps: live equalizer levels inside the 3 bars, play outline trace, checkmark draw & 3-dot wave */
.ap-bar {
  opacity: 0.72;
  transform-box: fill-box;
  transform-origin: bottom center;
  animation: in-eq 2.2s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.28s);
}
.ap-play {
  stroke-dasharray: 34 66;
  opacity: 0.82;
  filter: blur(0.4px);
  animation: in-orbit 3.6s linear infinite;
}
.ap-check {
  stroke-dasharray: 100 100;
  stroke-dashoffset: 100;
  opacity: 0.82;
  animation: in-check-draw 3.8s ease-in-out infinite;
}
.ap-dot {
  opacity: 0;
  animation: in-dot-wave 2s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.24s);
}

/* Speed: sequential green -> yellow -> red gauge arc wave + needle gleam + hub pulse */
.sp-arc {
  stroke-dasharray: 48 100;
  stroke-dashoffset: 100;
  opacity: 0;
  mix-blend-mode: screen;
  filter: blur(1.4px);
  animation: in-gauge-seg 3.6s ease-in-out infinite;
}
.sp-arc-0 {
  animation-delay: 0s;
}
.sp-arc-1 {
  animation-delay: 0.65s;
}
.sp-arc-2 {
  animation-delay: 1.3s;
}
.sp-needle {
  stroke-dasharray: 34 66;
  opacity: 0.78;
  mix-blend-mode: screen;
  filter: blur(0.7px);
  animation: in-trace 3.6s ease-in-out 0.35s infinite;
}
.sp-hub {
  opacity: 0;
  mix-blend-mode: screen;
  animation: in-pulse 3.6s ease-in-out infinite;
}

/* Privacy: inner shield scanline + rim glint + shackle gleam + keyhole pulse */
.pr-scan {
  opacity: 0;
  mix-blend-mode: screen;
  filter: blur(1.8px);
  animation: in-shield-scan 4.2s ease-in-out infinite;
}
.pr-rim {
  stroke-dasharray: 22 78;
  opacity: 0.76;
  mix-blend-mode: screen;
  filter: blur(0.6px);
  animation: in-orbit 5.2s linear infinite;
}
.pr-shackle {
  stroke-dasharray: 32 68;
  opacity: 0.8;
  mix-blend-mode: screen;
  filter: blur(0.9px);
  animation: in-trace 4.2s ease-in-out 1.1s infinite;
}
.pr-keyhole {
  opacity: 0;
  animation: in-pulse 4.2s ease-in-out 1.5s infinite;
}

/* Fix it: smooth highlight gliding around the lifebuoy tube midline + amber rope glint */
.fx-ring {
  stroke-dasharray: 24 76;
  opacity: 0.56;
  mix-blend-mode: screen;
  filter: blur(3px);
  animation: in-orbit 5.2s linear infinite;
}
.fx-rope {
  stroke-dasharray: 16 84;
  opacity: 0.74;
  mix-blend-mode: screen;
  filter: blur(0.8px);
  animation: in-orbit-rev 6.2s linear infinite;
}

/* Safety Net: recovery light flowing counter-clockwise into the arrowhead + 3 restored document lines */
.sf-arrow {
  stroke-dasharray: 28 72;
  opacity: 0.66;
  mix-blend-mode: screen;
  filter: blur(2.2px);
  animation: in-orbit 3.6s linear infinite;
}
.sf-head {
  opacity: 0;
  mix-blend-mode: screen;
  animation: in-head-flash 3.6s ease-in-out infinite;
}
.sf-line {
  stroke-dasharray: 100 100;
  stroke-dashoffset: 100;
  opacity: 0.82;
  animation: in-line-restore 3.6s ease-in-out infinite;
  animation-delay: calc(var(--i) * 0.36s);
}

/* Faster active cadence while Care Check is scanning. */
.figure.is-loading .icon-inner * {
  animation-duration: 1.8s !important;
}

@keyframes in-pulse {
  0%,
  100% {
    opacity: 0.06;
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
    opacity: 0.74;
  }
  58% {
    opacity: 0;
  }
}
@keyframes in-twinkle {
  0%,
  100% {
    opacity: 0.08;
    transform: scale(0.76);
  }
  40% {
    opacity: 0.96;
    transform: scale(1.14);
  }
  75% {
    opacity: 0.12;
    transform: scale(0.84);
  }
}
@keyframes in-bristle-sweep {
  0%,
  16% {
    opacity: 0;
    transform: translate(-14px, -10px) rotate(36deg);
  }
  46% {
    opacity: 0.68;
  }
  80%,
  100% {
    opacity: 0;
    transform: translate(32px, 22px) rotate(36deg);
  }
}
@keyframes in-trace {
  0%,
  15% {
    stroke-dashoffset: 100;
    opacity: 0;
  }
  30% {
    opacity: 0.8;
  }
  72% {
    opacity: 0.75;
  }
  88%,
  100% {
    stroke-dashoffset: -36;
    opacity: 0;
  }
}
@keyframes in-eq {
  0%,
  100% {
    transform: scaleY(0.18);
    opacity: 0.4;
  }
  45% {
    transform: scaleY(1);
    opacity: 0.82;
  }
}
@keyframes in-check-draw {
  0%,
  14% {
    stroke-dashoffset: 100;
    opacity: 0;
  }
  26% {
    opacity: 0.84;
  }
  58% {
    stroke-dashoffset: 0;
    opacity: 0.84;
  }
  82%,
  100% {
    stroke-dashoffset: 0;
    opacity: 0;
  }
}
@keyframes in-dot-wave {
  0%,
  100% {
    opacity: 0;
  }
  36% {
    opacity: 0.76;
  }
  70% {
    opacity: 0;
  }
}
@keyframes in-gauge-seg {
  0%,
  10% {
    stroke-dashoffset: 100;
    opacity: 0;
  }
  24% {
    opacity: 0.88;
  }
  52% {
    stroke-dashoffset: -52;
    opacity: 0.72;
  }
  65%,
  100% {
    stroke-dashoffset: -52;
    opacity: 0;
  }
}
@keyframes in-shield-scan {
  0%,
  12% {
    transform: translateY(-4px);
    opacity: 0;
  }
  28% {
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
@keyframes in-head-flash {
  0%,
  66%,
  100% {
    opacity: 0;
  }
  84% {
    opacity: 0.62;
  }
}
@keyframes in-line-restore {
  0%,
  12% {
    stroke-dashoffset: 100;
    opacity: 0;
  }
  28% {
    opacity: 0.84;
  }
  62% {
    stroke-dashoffset: 0;
    opacity: 0.84;
  }
  86%,
  100% {
    stroke-dashoffset: 0;
    opacity: 0;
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
