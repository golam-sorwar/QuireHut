<script setup lang="ts">
import { computed, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import SidePanel from '@/components/work/SidePanel.vue';
/** Names for cells, which make a formula easier to read. */
const props = defineProps<{ address: string; busy: boolean; names: [name: string, target: string][] }>();
const emit = defineEmits<{ close: []; add: [name: string]; remove: [name: string]; go: [target: string] }>();
const name = ref('');
const old = computed(() => props.names.find(([n]) => n.toLowerCase() === name.value.trim().toLowerCase()));
const plain = (target: string) =>
  target
    .replaceAll('$', '')
    .replace(/^'((?:[^']|'')+)'!/, (_, s: string) => s.replaceAll("''", "'") + ' · ')
    .replace(/^([^·!]+)!/, '$1 · ');
</script>
<template>
  <SidePanel size="sheet" title="Names" @close="emit('close')">
    <form
      class="stack"
      @submit.prevent="
        emit('add', name.trim());
        name = '';
      "
    >
      <label class="stack"
        >Name for {{ address }}<input class="input" required maxlength="64" placeholder="Sales" v-model="name" />
      </label>
      <p class="hint">
        {{ old ? `${old[0]} stands for ${plain(old[1])} now.` : 'Use the name in a formula, such as =SUM(Sales).' }}
      </p>
      <button class="btn primary" :disabled="busy || !address">
        <AppIcon :name="old ? 'pen' : 'plus'" :size="16" />{{ old ? 'Change name' : 'Add name' }}
      </button>
    </form>
    <ul v-if="names.length">
      <li v-for="[label, target] in names" :key="label + target" class="row">
        <button type="button" class="btn quiet grow" :title="'Go to ' + label" @click="emit('go', target)">
          <strong>{{ label }}</strong><span class="hint clip">{{ plain(target) }}</span>
        </button>
        <button
          type="button"
          class="icon-btn"
          :aria-label="'Remove ' + label"
          :title="'Remove ' + label"
          :disabled="busy"
          @click="emit('remove', label)"
        >
          <AppIcon name="trash" :size="16" />
        </button>
      </li>
    </ul>
    <p v-else class="hint">This workbook has no names yet.</p>
  </SidePanel>
</template>
<style scoped>
ul {
  list-style: none;
  margin: 16px 0 0;
  padding: 0;
}
li button.grow {
  display: grid;
  justify-content: start;
  justify-items: start;
  text-align: left;
  height: auto;
  padding: 6px 8px;
  min-width: 0;
}
</style>
