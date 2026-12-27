<script setup lang="ts">
import { useId } from 'vue';
import type { Section } from '@/lib/system-care/contract';
defineProps<{ completed: Section[]; working: boolean }>();
const id = useId();
const layers = [
  { key: 'maintenance', color: '#cfe07a' },
  { key: 'privacy', color: '#c9b6ff' },
  { key: 'storage', color: '#6fe0e6' },
  { key: 'apps', color: '#8cc4ff' },
  { key: 'performance', color: '#ffc45c' },
  { key: 'cleanup', color: '#4ed98a' },
] as const;
</script>
<template>
  <svg viewBox="0 0 310 204" class="sheets" :class="{ working }" aria-hidden="true">
    <defs>
      <linearGradient :id="id" x1="0" x2="1" y1="0" y2="0.8">
        <stop stop-color="#fff" stop-opacity=".85" />
        <stop offset=".54" stop-color="#fff" stop-opacity=".08" />
        <stop offset="1" stop-color="#083a28" stop-opacity=".1" />
      </linearGradient>
    </defs>
    <ellipse cx="151" cy="145" rx="112" ry="40" fill="#021b14" opacity=".22" />
    <g
      v-for="({ key, color }, i) in layers"
      :key="key"
      class="sheet"
      :class="{ lit: completed.includes(key) }"
      :style="{ '--level': i, '--signal': color }"
    >
      <path
        d="M37 108 Q33 105 40 102 L149 61 Q154 59 159 61 L247 92 272 110 Q277 114 269 117 L161 163 Q155 166 149 163Z"
        :fill="color"
        stroke="#fff"
        stroke-opacity=".72"
      />
      <path
        d="M37 108 Q33 105 40 102 L149 61 Q154 59 159 61 L247 92 272 110 Q277 114 269 117 L161 163 Q155 166 149 163Z"
        :fill="'url(#' + id + ')'"
      />
      <path d="M246 92 224 112 273 113Z" fill="#fff" fill-opacity=".72" />
      <path d="M224 112 194 123 272 114Z" fill="#072718" opacity=".24" />
      <g v-if="i === 5" transform="translate(152 109) scale(1 .55) rotate(-35)" fill="#0d5c36">
        <path d="M-39 6 -1 -35 38 6V40H10V14H-9V40H-39Z" fill-opacity=".88" />
        <path d="M-1 -35V-1 L38 6Z" fill="#fff" />
      </g>
    </g>
    <path
      d="M262 26Q261 39 249 40Q261 41 262 54Q263 41 275 40Q263 39 262 26M46 121Q45 131 35 132Q45 133 46 143Q47 133 57 132Q47 131 46 121"
      fill="#ffe1a3"
    />
  </svg>
</template>
<style scoped>
.sheets {
  width: 100%;
  height: auto;
  max-height: 210px;
  overflow: visible;
}
.sheet {
  transform: translateY(calc(10px - var(--level) * 10px));
  transition:
    transform 0.32s ease,
    opacity 0.28s ease;
  opacity: 0.82;
}
.working .sheet {
  transform: translateY(calc(26px - var(--level) * 16px));
  opacity: 0.38;
}
.working .lit {
  opacity: 1;
  transform: translateY(calc(19px - var(--level) * 16px));
  filter: drop-shadow(0 2px 6px var(--signal));
}
</style>
