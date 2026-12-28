<script setup lang="ts">
import { ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
const props = defineProps<{ folder: string; folders: Iterable<string> }>();
const emit = defineEmits<{ close: []; apply: [folder: string] }>();
const name = ref(props.folder);
</script>
<template>
  <ModalDialog title="Organize note" @close="emit('close')">
    <form class="stack" @submit.prevent="emit('apply', name.trim())">
      <label
        >Folder<input
          class="input"
          v-model="name"
          autofocus
          maxlength="52"
          pattern="[^,]+"
          placeholder="No folder"
          list="folders"
      /></label>
      <datalist id="folders"><option v-for="item of folders" :key="item" :value="item" /></datalist>
      <p class="muted">
        Folders use tags such as folder/Work. Your files stay in the notebook. Leave the field blank to remove the folder.
      </p>
      <div class="actions">
        <button type="button" class="btn" @click="emit('close')">Cancel</button
        ><button type="submit" class="btn primary">Apply</button>
      </div>
    </form>
  </ModalDialog>
</template>
