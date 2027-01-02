<script setup lang="ts">
import { computed, ref } from 'vue';
import { boundary, quietParts, type Interval } from '@/lib/clipTimeline';

const props = defineProps<{ wave: number[]; duration: number; removed: Interval[] }>();
defineEmits<{ select: [from: number, to: number] }>();
const open = ref(false);
const gap = ref(0.6);
const before = ref(0.1);
const after = ref(0.1);
const index = ref(0);
const pauses = computed(() =>
  quietParts(props.wave, props.duration, gap.value, before.value, after.value).filter(
    ([a, b]) => !props.removed.some(([x, y]) => a < y && b > x),
  ),
);
const position = computed(() => Math.min(index.value, pauses.value.length - 1));
const current = computed(() => pauses.value[position.value]);
</script>
<template>
  <details @toggle="open = ($event.target as HTMLDetailsElement).open">
    <summary class="label">Review quiet parts</summary>
    <div v-if="open" class="review">
      <p class="hint">Suggestions use the first track’s mono overview. Check each range by ear before removing it.</p>
      <div class="limits">
        <label class="label"
          >Minimum gap
          <select class="select" v-model="gap" @change="index = 0">
            <option v-for="seconds in [0.2, 0.4, 0.6, 1, 2, 3, 5]" :key="seconds" :value="seconds">{{ seconds }} s</option>
          </select>
        </label>
        <label class="label"
          >Keep before
          <select class="select" v-model="before" @change="index = 0">
            <option v-for="seconds in [0, 0.05, 0.1, 0.2, 0.5]" :key="seconds" :value="seconds">{{ seconds }} s</option>
          </select>
        </label>
        <label class="label"
          >Keep after
          <select class="select" v-model="after" @change="index = 0">
            <option v-for="seconds in [0, 0.05, 0.1, 0.2, 0.5]" :key="seconds" :value="seconds">{{ seconds }} s</option>
          </select>
        </label>
      </div>
      <div v-if="current" class="row num">
        <span class="hint grow"
          >{{ position + 1 }} of {{ pauses.length }} · {{ boundary(current[0]) }} – {{ boundary(current[1]) }}</span
        >
        <button type="button" class="link" :disabled="!position" @click="index = position - 1">Previous</button>
        <button type="button" class="link" :disabled="position + 1 >= pauses.length" @click="index = position + 1">Next</button>
        <button type="button" class="btn" @click="$emit('select', current[0], current[1])">Select gap</button>
      </div>
      <p v-else class="hint">No more quiet parts match these settings.</p>
    </div>
  </details>
</template>
<style scoped>
summary {
  cursor: pointer;
}
.review,
.limits {
  display: grid;
  gap: 10px;
}
.review {
  padding-top: 8px;
}
.limits {
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 112px), 1fr));
}
label {
  display: grid;
  gap: 4px;
}
</style>
