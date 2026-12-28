<script setup lang="ts">
import { ref } from 'vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { conditions, type Highlight } from './highlight';
defineProps<{ address: string; busy: boolean }>();
const emit = defineEmits<{ close: []; highlight: [rule: Highlight] }>();
const kind = ref<Highlight['kind']>('greater'),
  criterion = ref(''),
  highlightColour = ref('#f3bc61');
</script>
<template>
  <SidePanel title="Highlight cells" @close="emit('close')">
    <fieldset class="stack" :disabled="busy">
      <legend class="clip">{{ address }}</legend>
      <form class="stack" @submit.prevent="emit('highlight', { kind, value: criterion, fill: highlightColour })">
        <p class="hint">Apply colours to matching cells in this selection. The colours stay fixed when values change.</p>
        <label class="stack"
          >Condition
          <select class="select" v-model="kind" @change="criterion = ''">
            <option v-for="(label, id) of conditions" :key="id" :value="id">{{ label }}</option>
          </select>
        </label>
        <label class="stack" v-if="kind === 'greater' || kind === 'less'"
          >Compare with
          <input
            class="input"
            type="number"
            step="any"
            :value="criterion"
            @input="criterion = ($event.target as HTMLInputElement).value"
            required
          />
        </label>
        <label class="stack" v-if="kind === 'contains'"
          >Text to find
          <input class="input" v-model="criterion" maxlength="1024" required />
        </label>
        <label class="row"
          ><input type="color" v-model="highlightColour" /> {{ kind === 'scale' ? 'Highest colour' : 'Highlight colour' }}</label
        >
        <div
          v-if="kind === 'scale'"
          class="scale"
          :style="{ background: 'linear-gradient(to right,#ffffff,' + highlightColour + ')' }"
        ></div>
        <button class="btn primary" type="submit">Apply highlights</button>
        <p class="hint">
          {{
            kind === 'duplicate' || kind === 'contains'
              ? 'Checks visible text, ignoring case and empty cells.'
              : 'Checks numeric cells only. Empty cells and text codes are skipped.'
          }}
          Text colour adjusts for contrast.
        </p>
      </form>
    </fieldset>
  </SidePanel>
</template>
<style scoped>
.scale {
  height: 12px;
  border: 1px solid var(--line);
  border-radius: 4px;
}
fieldset {
  min-width: 0;
  border: 0;
  padding: 0;
}
legend {
  font-weight: 600;
  margin-bottom: 12px;
  max-width: 100%;
}
input[type='color'] {
  height: 32px;
  width: 40px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--panel);
}
</style>
