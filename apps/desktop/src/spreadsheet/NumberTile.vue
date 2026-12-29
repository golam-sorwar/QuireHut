<script setup lang="ts">
import { computed, useId } from 'vue';
import { changed, changeWords, large } from './bigNumber';

/** One large number with its name. It is drawn as a picture, so it can be saved and sent like a chart. */
const props = defineProps<{
  name: string;
  value: number | null;
  /** Used instead of the number, such as for a day. */
  text?: string;
  other?: { name: string; value: number | null };
  accent?: string;
}>();
const id = useId();
const full = new Intl.NumberFormat(undefined, { maximumFractionDigits: 6 });
const change = computed(() => changed(props.value, props.other?.value));
const figure = computed(() => props.text || (props.value == null ? '—' : large(props.value)));
const direction = computed(() => Math.sign(change.value?.difference ?? 0));
const cut = (text: string, most: number) => (text.length > most ? text.slice(0, most - 1) + '…' : text);
const words = computed(() =>
  [
    `${props.name}: ${props.text || (props.value == null ? 'no number' : full.format(props.value))}`,
    change.value ? `${changeWords(change.value)} compared with ${props.other!.name}` : '',
  ]
    .filter(Boolean)
    .join('. '),
);
/** Long numbers get smaller letters and keep all of their digits. */
const size = computed(() => Math.min(56, Math.floor(296 / (figure.value.length * 0.58))));
</script>
<template>
  <svg
    role="img"
    :aria-labelledby="id"
    :viewBox="`0 0 320 ${other ? 148 : 104}`"
    width="320"
    :height="other ? 148 : 104"
    fill="currentColor"
    font-family="sans-serif"
  >
    <title :id="id">{{ words }}</title>
    <text x="12" y="26" font-size="14" opacity=".75">{{ cut(name, 40) }}</text>
    <text x="12" y="82" font-weight="600" :font-size="size">{{ figure }}</text>
    <g v-if="other && change" font-size="14">
      <path v-if="direction > 0" d="M12 114l6-10 6 10z" :fill="accent" />
      <path v-else-if="direction < 0" d="M12 104l6 10 6-10z" :fill="accent" />
      <path v-else d="M12 108h12v3h-12z" :fill="accent" />
      <text x="31" y="114" font-weight="600">{{ changeWords(change) }}</text>
      <text x="12" y="136" font-size="12" opacity=".75">{{ cut('compared with ' + other.name, 48) }}</text>
    </g>
    <text v-else-if="other" x="12" y="114" font-size="12" opacity=".75">There is nothing to compare.</text>
  </svg>
</template>
<style scoped>
svg {
  display: block;
  width: 100%;
  max-width: 420px;
  height: auto;
}
</style>
