<script setup lang="ts">
import { ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
/** Asks for the folder of a note, or for a folder or tag for several. */
const props = defineProps<{ folder: string; folders: Iterable<string>; tag?: boolean; several?: number }>();
const emit = defineEmits<{ close: []; apply: [name: string] }>();
const name = ref(props.folder);
/** Empty parts of a folder in a folder have no meaning. */
const clean = () =>
  props.tag
    ? name.value.trim()
    : name.value
        .split('/')
        .map((part) => part.trim())
        .filter(Boolean)
        .join('/');
</script>
<template>
  <ModalDialog :title="several ? (tag ? 'Tag ' : 'Move ') + several + ' notes' : 'Organize note'" @close="emit('close')">
    <form class="stack" @submit.prevent="emit('apply', clean())">
      <label
        >{{ tag ? 'Tag' : 'Folder'
        }}<input
          class="input"
          v-model="name"
          autofocus
          maxlength="120"
          :required="tag"
          pattern="[^,]+"
          :placeholder="tag ? 'For example garden' : 'No folder'"
          list="folders"
      /></label>
      <datalist id="folders"><option v-for="item of folders" :key="item" :value="item" /></datalist>
      <p v-if="!tag" class="muted">
        Folders use tags such as folder/Work. Your files stay in the notebook. Write Work/Plans for a folder in a folder. Leave
        the field blank to remove the folder.
      </p>
      <div class="actions">
        <button type="button" class="btn" @click="emit('close')">Cancel</button
        ><button type="submit" class="btn primary">Apply</button>
      </div>
    </form>
  </ModalDialog>
</template>
