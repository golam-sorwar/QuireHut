<script setup lang="ts">
import ModalDialog from '@/components/ModalDialog.vue';
defineProps<{ action: 'Copy' | 'Download' }>();
const emit = defineEmits<{ accept: []; close: [] }>();
</script>
<template>
  <ModalDialog :title="action + ' the original response?'" @close="emit('close')">
    <p>The response may contain passwords, tokens and other private values. No additional values will be covered.</p>
    <p v-if="action === 'Download'">Known secrets may already be covered. Check the file before using it.</p>
    <div class="row">
      <button type="button" class="btn" autofocus @click="emit('close')">Cancel</button>
      <button type="button" class="btn danger" @click="emit('accept')">{{ action }} without covering</button>
    </div>
  </ModalDialog>
</template>
