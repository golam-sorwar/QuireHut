<script setup lang="ts">
import { useId } from 'vue';
import type { Section } from '@/lib/system-care/contract';

defineProps<{ kind: Section }>();

// Each visited panel stays mounted, so paint servers must be unique to this illustration.
const id = useId();
const fill = (name: string) => 'url(#' + id + '-' + name + ')';
</script>

<template>
  <svg viewBox="0 0 160 140" aria-hidden="true" focusable="false" stroke-linecap="round" stroke-linejoin="round">
    <defs>
      <linearGradient :id="id + '-porcelain'" x1=".2" y1=".05" x2=".8" y2="1">
        <stop stop-color="#fff" />
        <stop offset=".68" stop-color="#d5fae7" />
        <stop offset="1" stop-color="#81c6ab" />
      </linearGradient>
      <linearGradient :id="id + '-glass'" x1=".3" y1="0" x2=".66" y2="1">
        <stop stop-color="#bfffdc" />
        <stop offset=".42" stop-color="var(--qh-mint)" />
        <stop offset="1" stop-color="#119361" />
      </linearGradient>
      <linearGradient :id="id + '-facet'" x1=".1" y1="1" x2=".86" y2="0">
        <stop stop-color="#072e29" />
        <stop offset=".6" stop-color="var(--qh-forest)" />
        <stop offset="1" stop-color="#27c681" />
      </linearGradient>
      <linearGradient :id="id + '-amber'" x1="0" y1="0" x2=".85" y2="1">
        <stop stop-color="#fff1ae" />
        <stop offset=".66" stop-color="var(--qh-amber)" />
        <stop offset="1" stop-color="var(--qh-amber-depth)" />
      </linearGradient>
      <path :id="id + '-spark'" d="M0-15Q2.2-2.2 15 0Q2.2 2.2 0 15Q-2.2 2.2-15 0Q-2.2-2.2 0-15Z" />
    </defs>
    <ellipse cx="80" cy="122" rx="45" ry="5" class="shadow" />
    <g v-if="kind === 'cleanup'">
      <path d="M70 87H90L94 111L104 115Q106 119 100 119H60Q54 119 56 115L66 111Z" :fill="fill('porcelain')" />
      <path d="M69 94H91L92 102L67 108Z" fill="#07593c" opacity=".28" />
      <rect x="22" y="24" width="116" height="73" rx="10" :fill="fill('porcelain')" stroke="white" />
      <rect x="27" y="29" width="106" height="56" rx="6" :fill="fill('facet')" />
      <path d="M27 67Q64 56 81 29H33Q27 29 27 35Z" fill="white" opacity=".13" />
      <circle cx="80" cy="91" r="2" fill="var(--qh-forest)" />
      <use :href="'#' + id + '-spark'" transform="translate(73 58) scale(1.48)" fill="white" />
      <use :href="'#' + id + '-spark'" transform="translate(97 43) scale(.7)" :fill="fill('glass')" />
      <use
        :href="'#' + id + '-spark'"
        transform="translate(130 25) scale(1.23)"
        :fill="fill('amber')"
        stroke="#ffedb2"
        stroke-width=".7"
      />
    </g>
    <g v-else-if="kind === 'storage'">
      <path
        d="M23 104L15 41Q14 31 24 31H57Q62 31 66 36L73 44H126Q135 44 135 54V102Q135 112 125 112H32Q24 112 23 104Z"
        :fill="fill('glass')"
        stroke="#91ffc3"
      />
      <g transform="rotate(-8 80 70)">
        <rect x="44" y="26" width="75" height="76" rx="6" :fill="fill('amber')" />
        <rect x="33" y="36" width="79" height="65" rx="6" :fill="fill('porcelain')" />
        <path d="M43 47H82M43 54H60" stroke="#88bfac" stroke-width="3" />
      </g>
      <path
        d="M24 104L30 67Q31 59 40 59H135Q145 59 143 69L136 105Q135 113 125 113H33Q22 113 24 104Z"
        :fill="fill('glass')"
        stroke="#a3fdd4"
      />
      <path d="M25 101L30 67Q31 59 40 59H106Q85 85 25 101Z" fill="white" opacity=".21" />
      <path d="M106 100H122" stroke="white" stroke-width="4" />
    </g>
    <g v-else-if="kind === 'apps'">
      <g transform="rotate(-7 80 70)">
        <rect x="27" y="24" width="106" height="100" rx="23" :fill="fill('facet')" opacity=".6" />
        <rect
          x="27"
          y="16"
          width="106"
          height="100"
          rx="23"
          fill="white"
          fill-opacity=".09"
          stroke="#bafdda"
          stroke-opacity=".62"
        />
        <rect x="39" y="27" width="36" height="34" rx="9" :fill="fill('porcelain')" />
        <rect x="85" y="27" width="36" height="34" rx="9" :fill="fill('glass')" />
        <rect x="39" y="71" width="36" height="34" rx="9" :fill="fill('glass')" />
        <path d="M50 95L56 86L60 90L65 82L71 95Z" fill="var(--qh-forest)" opacity=".72" />
        <circle cx="53" cy="81" r="3" fill="white" />
        <path d="M99 37L110 44L99 51Z" fill="white" stroke="white" stroke-width="2.5" />
      </g>
      <g transform="rotate(10 111 88)">
        <rect x="87" y="61" width="48" height="47" rx="14" :fill="fill('amber')" stroke="#ffedb2" />
        <path d="M102 93L120 75M103 75H120V92" fill="none" stroke="white" stroke-width="5" />
      </g>
    </g>
    <g v-else-if="kind === 'privacy'">
      <path d="M80 13Q106 27 130 29V59Q130 101 80 126Q30 101 30 59V29Q54 27 80 13Z" :fill="fill('porcelain')" stroke="white" />
      <path d="M80 21Q103 33 122 35V59Q122 96 80 117Q38 96 38 59V35Q57 33 80 21Z" :fill="fill('facet')" />
      <path d="M80 21V117Q38 96 38 59V35Q57 33 80 21Z" :fill="fill('glass')" opacity=".73" />
      <path d="M65 64V55A15 15 0 0 1 95 55V64" fill="none" stroke="white" stroke-width="6" />
      <rect x="56" y="59" width="48" height="34" rx="9" :fill="fill('porcelain')" />
      <path d="M80 76V81" stroke="var(--qh-forest)" stroke-width="4" />
      <circle cx="80" cy="73" r="4" fill="var(--qh-forest)" />
      <use :href="'#' + id + '-spark'" transform="translate(124 36)" :fill="fill('amber')" />
    </g>
    <g v-else-if="kind === 'performance'">
      <circle cx="80" cy="69" r="53" :fill="fill('glass')" stroke="#d7ffec" />
      <circle cx="80" cy="69" r="46" :fill="fill('facet')" />
      <g fill="none" stroke="white">
        <path d="M48 91A39 39 0 1 1 112 91" stroke-width="3.5" />
        <path d="M80 30V38M55 39L60 45M105 39L100 45M41 69H49M119 69H111" stroke-width="3" />
        <path d="M63 101H97" stroke-width="3.5" opacity=".7" />
      </g>
      <path d="M76 61L116 45L85 75Z" :fill="fill('amber')" stroke="#ffe5a7" />
      <circle cx="80" cy="69" r="10" :fill="fill('porcelain')" />
      <circle cx="80" cy="69" r="4" fill="var(--qh-forest)" />
      <path d="M34 68A46 46 0 0 1 94 25Q74 66 34 68" fill="white" opacity=".08" />
    </g>
    <g v-else>
      <g transform="rotate(-6 80 68)">
        <rect x="24" y="25" width="100" height="89" rx="16" :fill="fill('porcelain')" />
        <path d="M24 51V40Q24 25 40 25H108Q124 25 124 40V51Z" :fill="fill('glass')" />
        <path d="M49 19V35M99 19V35" stroke="white" stroke-width="7" />
        <g fill="var(--qh-forest)" fill-opacity=".65">
          <circle v-for="x in [44, 64, 84, 104]" :key="x" :cx="x" cy="66" r="4" />
          <circle v-for="x in [44, 64, 84]" :key="x + 1" :cx="x" cy="82" r="4" />
          <circle v-for="x in [44, 64]" :key="x + 2" :cx="x" cy="98" r="4" />
        </g>
      </g>
      <circle cx="113" cy="94" r="27" :fill="fill('facet')" stroke="#aeffd8" stroke-width="2" />
      <path d="M100 94L109 103L126 85" fill="none" stroke="white" stroke-width="5" />
      <use :href="'#' + id + '-spark'" transform="translate(119 24)" :fill="fill('amber')" />
    </g>
  </svg>
</template>

<style scoped>
.shadow {
  fill: #052d22;
  opacity: 0.46;
  filter: blur(4px);
}
</style>
