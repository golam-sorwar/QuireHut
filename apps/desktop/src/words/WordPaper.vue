<script setup lang="ts">
import { reactive } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import type { Paper } from './review';

const props = defineProps<{ paper?: Paper }>();
const emit = defineEmits<{ apply: [paper: Paper]; close: [] }>();
const draft = reactive<Paper>({
  size: 'A4',
  margin: 25,
  landscape: false,
  numbers: false,
  header: '',
  footer: '',
  ...props.paper,
});
</script>
<template>
  <Teleport to="body">
    <ModalDialog title="Page setup" @close="emit('close')">
      <form class="settings" @submit.prevent="emit('apply', { ...draft })">
        <p>These settings apply to every page in the Word copy and PDF. Use Show pages to check the layout.</p>
        <div class="paper">
          <label
            >Paper size
            <select class="input" v-model="draft.size" aria-label="Paper size">
              <option>A4</option>
              <option>Letter</option>
              <option>Legal</option>
            </select>
          </label>
          <label
            >Margins in mm
            <input class="input" type="number" v-model.number="draft.margin" required min="15" max="45" step="1" />
          </label>
        </div>
        <label><input type="checkbox" v-model="draft.landscape" aria-label="Landscape" /> Landscape</label>
        <label>Header<input class="input" type="text" v-model="draft.header" aria-label="Header" maxlength="120" /></label>
        <label>Footer<input class="input" type="text" v-model="draft.footer" aria-label="Footer" maxlength="120" /></label>
        <label><input type="checkbox" v-model="draft.numbers" /> Add page numbers to the footer</label>
        <div class="row">
          <button type="button" class="btn" @click="emit('close')">Cancel</button
          ><button type="submit" class="btn primary">Apply page setup</button>
        </div>
      </form>
    </ModalDialog>
  </Teleport>
</template>
<style scoped>
.settings,
.paper {
  display: grid;
  gap: 14px;
}
.paper {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.settings .input {
  display: block;
  width: 100%;
  margin-top: 5px;
}
.settings .row {
  justify-content: flex-end;
}
</style>
