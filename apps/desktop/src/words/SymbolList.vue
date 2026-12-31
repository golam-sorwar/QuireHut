<script setup lang="ts">
import { computed, ref } from 'vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { byCode, symbols } from './symbols';

const emit = defineEmits<{ close: []; pick: [sign: string] }>();
const query = ref(''),
  code = ref('');
const groups = computed(() => {
  const words = query.value.trim().toLowerCase();
  return Object.entries(symbols)
    .map(([title, list]) => ({
      title,
      list: list.filter(([sign, name]) => sign === words || name.toLowerCase().includes(words)),
    }))
    .filter((g) => g.list.length);
});
const own = computed(() => byCode(code.value));
</script>
<template>
  <ModalDialog title="Insert symbol" @close="emit('close')">
    <input v-model="query" class="input" type="search" aria-label="Find a symbol" placeholder="Search by name" />
    <div class="scroll all">
      <section v-for="g of groups" :key="g.title">
        <h3>{{ g.title }}</h3>
        <div class="symbols">
          <button
            v-for="[sign, name] of g.list"
            :key="sign"
            type="button"
            class="btn"
            :aria-label="name"
            :title="name"
            @click="emit('pick', sign)"
          >
            {{ sign.trim() || '␣' }}
          </button>
        </div>
      </section>
      <p v-if="!groups.length">No symbol has this name. Use its code below.</p>
    </div>
    <form class="code" @submit.prevent="own && emit('pick', own)">
      <label>Code <input v-model="code" class="input" aria-label="Symbol code" maxlength="10" placeholder="U+00E9" /></label>
      <output>{{ own }}</output>
      <button class="btn" :disabled="!own">Insert</button>
      <button type="button" class="btn" @click="emit('close')">Cancel</button>
    </form>
    <p v-if="code.trim() && !own" role="status">Use the number of a sign, such as U+00E9.</p>
  </ModalDialog>
</template>
<style scoped>
.all {
  max-height: min(46vh, 340px);
  overflow: auto;
}
h3 {
  font-size: 13px;
  font-weight: 600;
  margin: 8px 0 4px;
}
.symbols {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(44px, 1fr));
  gap: 4px;
}
.symbols .btn {
  font-size: var(--text-xl);
  justify-content: center;
  min-height: 40px;
}
.code {
  display: flex;
  align-items: center;
  gap: 8px;
}
.code label {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1;
}
output {
  min-width: 24px;
  font-size: var(--text-xl);
}
</style>
