<script setup lang="ts">
import { ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
/** The words that say what a picture shows, for people who don't see it. */
const props = defineProps<{ value: string; busy?: boolean }>();
const emit = defineEmits<{ save: [text: string]; close: [] }>();
const text = ref(props.value);
const save = () => emit('save', text.value.replace(/\s+/g, ' ').trim());
</script>
<template>
  <ModalDialog title="Describe the picture" @close="emit('close')">
    <form class="stack" @submit.prevent="save">
      <label
        >What it shows<textarea
          v-model="text"
          class="input"
          rows="3"
          maxlength="1000"
          aria-label="What the picture shows"
          aria-describedby="picture-text-help"
          @keydown.enter.prevent="save"
        />
      </label>
      <p id="picture-text-help">
        Screen readers read this aloud, and it is shown where the picture can’t be. Leave it empty for a decoration.
      </p>
      <div class="row">
        <button type="button" class="btn" @click="emit('close')">Cancel</button>
        <button class="btn primary" :disabled="busy">Save description</button>
      </div>
    </form>
  </ModalDialog>
</template>
