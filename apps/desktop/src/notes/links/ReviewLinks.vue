<script setup lang="ts">
import { ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import DiffList from '@/markdown/DiffList.vue';
import type { useRelinking } from './relinking';
const props = defineProps<{ review: NonNullable<ReturnType<typeof useRelinking>['review']['value']> }>();
const chosen = ref(props.review.items.map((item) => item.id));
</script>
<template>
  <ModalDialog wide title="Update links after renaming?" @close="review.finish([])">
    <p>The new title is saved. Choose which notes to update.</p>
    <p v-if="review.partial" role="status">
      Some links could not be checked or had more than one possible destination. They will not change.
    </p>
    <div class="scroll changes">
      <section v-for="item in review.items" :key="item.id">
        <label><input type="checkbox" v-model="chosen" :value="item.id" /> {{ item.title || 'Untitled' }}</label>
        <DiffList :hunks="item.changes" />
      </section>
    </div>
    <div class="actions">
      <button class="btn" type="button" @click="review.finish([])">Keep links unchanged</button>
      <button
        v-if="review.items.length"
        class="btn primary"
        type="button"
        :disabled="!chosen.length"
        @click="review.finish(chosen)"
      >
        Update links
      </button>
    </div>
  </ModalDialog>
</template>
<style scoped>
.changes {
  max-height: 50vh;
  overflow-wrap: anywhere;
}
label {
  display: block;
  margin-block: 12px;
}
.actions {
  flex-wrap: wrap;
}
</style>
