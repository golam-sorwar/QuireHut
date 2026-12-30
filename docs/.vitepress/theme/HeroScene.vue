<script setup>
import Icon from './Icon.vue'

// The four pieces are those of the QuireHut house logo, drawn softly around the hero.
// Twelve format cards representing the full suite drift down both outer edges in two depth planes:
// [label, icon, accent, depth, left, durationSeconds, delaySeconds].
const sheets = [
  ['PDF', 'pdf', 'forest', 'near', '3.5%', 17, 0],
  ['DOCX', 'text', 'navy', 'near', '12%', 21, -7],
  ['XLSX', 'table', 'forest', 'near', '6%', 19, -12],
  ['MD', 'book', 'amber', 'far', '16%', 25, -4],
  ['PNG', 'image', 'amber', 'far', '1.5%', 24, -15],
  ['MP4', 'media', 'navy', 'far', '10.5%', 26, -2],

  ['JSON', 'code', 'navy', 'near', '93.5%', 18, -3],
  ['EML', 'mail', 'amber', 'near', '84.5%', 22, -10],
  ['CSV', 'table', 'forest', 'near', '91%', 20, -16],
  ['OCR', 'scan', 'forest', 'far', '80.5%', 25, -6],
  ['ZIP', 'layers', 'navy', 'far', '96%', 24, -13],
  ['API', 'globe', 'amber', 'far', '86.5%', 27, -2]
]
</script>

<template>
  <div class="q-backdrop" aria-hidden="true"></div>
  <div class="q-house" aria-hidden="true">
    <svg viewBox="214 508 852 580" fill="none">
      <g class="q-piece q-piece-1">
        <path fill="#0d5c36" d="M214 467 624 168V405L483 508Q427 550 427 624H214Z" />
        <path class="q-sheen" fill="#4ed98a" d="M214 467 489 266Q427 324 427 410V624H214Z" />
      </g>
      <g class="q-piece q-piece-2">
        <path fill="#4ed98a" d="M656 168 1066 467V624H853Q853 550 797 508L656 405Z" />
        <path class="q-sheen" fill="#fff" d="M1066 467 791 266Q853 324 853 410V624H1066Z" />
      </g>
      <g class="q-piece q-piece-3">
        <path fill="#1b263b" d="M214 656H427V1088H379A165 165 0 0 1 214 923Z" />
        <path class="q-sheen" fill="#fff" d="M214 727Q232 874 427 890V1088H379A165 165 0 0 1 214 923Z" />
      </g>
      <g class="q-piece q-piece-4">
        <path fill="#f09a00" d="M853 656H1066Q1066 960 853 1088Z" />
        <path class="q-sheen" fill="#c77400" d="M853 790 1010 936Q950 1030 853 1088Z" />
      </g>
      <circle class="q-spark q-spark-1" cx="427" cy="624" r="7" fill="#4ed98a" />
      <circle class="q-spark q-spark-2" cx="853" cy="624" r="7" fill="#f09a00" />
    </svg>
    <span
      v-for="[name, icon, colour, depth, left, seconds, start] in sheets"
      :key="name"
      class="q-sheet"
      :class="['is-' + colour, 'is-' + depth]"
      :style="{ left, animationDuration: seconds + 's', animationDelay: start + 's' }"
    ><Icon :name="icon" :size="depth === 'far' ? 18 : 22" />{{ name }}</span>
  </div>
</template>
