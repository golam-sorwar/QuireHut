<script setup lang="ts">
import { onMounted, ref } from 'vue';
import type { CareProgram } from '@/bindings/CareProgram';
import { openProgram } from '@/lib/system-care/cleanup/idle';
defineProps<{ question: { programs: CareProgram[]; again: boolean } }>();
const emit = defineEmits<{ answer: [idle: boolean] }>();
const box = ref<HTMLElement>();
onMounted(() => box.value?.focus());
</script>
<template>
  <div ref="box" class="care-note" role="alert" tabindex="-1" data-testid="sc-idle-question">
    <p v-if="question.again">Another program started since your answer. Nothing has changed yet.</p>
    <p v-for="program in question.programs" :key="program">{{ openProgram(program) }}</p>
    <div class="care-actions">
      <button type="button" class="btn" data-testid="sc-idle-no" @click="emit('answer', false)">Leave these caches</button>
      <button type="button" class="btn primary" data-testid="sc-idle-yes" @click="emit('answer', true)">
        Nothing is installing
      </button>
    </div>
  </div>
</template>
