<script setup lang="ts">
import { ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { parts, type Part } from './special';
/** Pastes one part of what was copied in this workbook. */
defineProps<{ from: string; to: string; widths: boolean }>();
const emit = defineEmits<{ close: []; paste: [part: Part, turned: boolean] }>();
const part = ref<Part>('values'),
  turned = ref(false);
</script>
<template>
  <ModalDialog title="Paste special" @close="emit('close')">
    <form class="stack" @submit.prevent="emit('paste', part, turned && part !== 'widths')">
      <p class="hint">From {{ from }} to {{ to }}</p>
      <label v-for="(name, id) in parts" :key="id" class="row">
        <input type="radio" name="part" :value="id" v-model="part" :disabled="id === 'widths' && !widths" /> {{ name }}
      </label>
      <label class="row"><input type="checkbox" v-model="turned" :disabled="part === 'widths'" /> Turn rows into columns</label>
      <div class="row">
        <button class="btn" type="button" @click="emit('close')">Cancel</button>
        <button class="btn primary" autofocus><AppIcon name="paste" :size="16" />Paste</button>
      </div>
    </form>
  </ModalDialog>
</template>
