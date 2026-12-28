<script setup lang="ts">
import { ref } from 'vue';
import DropMenu from '@/components/work/DropMenu.vue';
import { borderKinds, borderStyle, lines, type BorderKind, type StyleOf } from './borders';
defineProps<{ disabled?: boolean }>();
const emit = defineEmits<{ pick: [style: StyleOf] }>();
const line = ref<(typeof lines)[number][0]>('thin'),
  colour = ref('#000000');
const strokes: Record<BorderKind, string> = {
  all: 'M4 4h16v16H4zM12 4v16M4 12h16',
  outer: 'M4 4h16v16H4z',
  inner: 'M12 4v16M4 12h16',
  none: '',
  top: 'M4 4h16',
  bottom: 'M4 20h16',
  left: 'M4 4v16',
  right: 'M20 4v16',
};
</script>
<template>
  <DropMenu label="Borders" icon="borders" :disabled="disabled">
    <template #default="{ close }">
      <div class="kinds">
        <button
          v-for="[kind, name] in borderKinds"
          :key="kind"
          type="button"
          class="btn quiet"
          :title="name"
          :aria-label="name"
          @click="
            close();
            emit('pick', borderStyle(kind, line + ' ' + colour));
          "
        >
          <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" aria-hidden="true">
            <path d="M4 4h16v16H4zM12 4v16M4 12h16" stroke-dasharray="1 2.200" opacity=".55" />
            <path :d="strokes[kind]" stroke-width="2" />
          </svg>
        </button>
      </div>
      <label
        >Line<select v-model="line" class="input">
          <option v-for="[id, name] in lines" :key="id" :value="id">{{ name }}</option>
        </select></label
      >
      <label>Colour<input v-model="colour" type="color" aria-label="Line colour" /></label>
    </template>
  </DropMenu>
</template>
<style scoped>
.kinds {
  display: grid;
  grid-template-columns: repeat(4, 36px);
  gap: 4px;
}
.kinds .btn {
  width: 36px;
  height: 36px;
  padding: 0;
}
label {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-top: 10px;
}
label .input {
  width: 96px;
}
label input[type='color'] {
  width: 40px;
  height: 28px;
  padding: 1px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 6px;
}
</style>
