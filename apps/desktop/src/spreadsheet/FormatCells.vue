<script setup lang="ts">
import { ref } from 'vue';
import SidePanel from '@/components/work/SidePanel.vue';
import { conditions, type Highlight } from './highlight';
import type { Style } from './edit';
defineProps<{ address: string; look?: Style; busy: boolean; hasCopy: boolean }>();
const emit = defineEmits<{ apply: [style: Style]; close: []; highlight: [rule: Highlight]; copyLook: []; pasteLook: [] }>();
const fill = ref('#d0eadf'),
  ink = ref('#185d48');
const once = ref(false),
  kind = ref<Highlight['kind']>('greater'),
  criterion = ref(''),
  highlightColour = ref('#f3bc61');
const choices = ['left', 'center', 'right'] as const;
</script>
<template>
  <SidePanel title="Format cells" @close="emit('close')">
    <fieldset class="stack" :disabled="busy">
      <legend class="clip">{{ address }}</legend>
      <div class="switch" role="group" aria-label="Format mode">
        <button class="btn" :aria-pressed="!once" @click="once = false">Appearance</button>
        <button class="btn" :aria-pressed="once" @click="once = true">Highlight once</button>
      </div>
      <form class="stack" v-if="once" @submit.prevent="emit('highlight', { kind, value: criterion, fill: highlightColour })">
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
      <template v-else>
        <div class="switch copy">
          <button
            class="btn"
            :disabled="!look || !Object.keys(look).length"
            title="Copy supported styles from the first selected cell"
            @click="emit('copyLook')"
          >
            Copy appearance
          </button>
          <button class="btn" :disabled="!hasCopy" @click="emit('pasteLook')">Paste appearance</button>
        </div>
        <label class="stack"
          >Font
          <select
            class="select"
            :value="look?.font"
            @change="emit('apply', { font: ($event.target as HTMLSelectElement).value })"
          >
            <option disabled value="">Keep current font</option>
            <option v-for="name in ['Arial', 'Calibri', 'Georgia', 'Times New Roman', 'Verdana', 'Courier New']" :key="name">
              {{ name }}
            </option>
          </select>
        </label>
        <label class="stack"
          >Size
          <input
            class="input"
            type="number"
            min="6"
            max="96"
            step="1"
            :value="look?.size ?? 12"
            @change="
              ($event.target as HTMLInputElement).checkValidity() &&
              emit('apply', { size: ($event.target as HTMLInputElement).valueAsNumber })
            "
            required
        /></label>
        <div class="row wrap">
          <button class="btn" :aria-pressed="!!look?.bold" @click="emit('apply', { bold: !look?.bold })"><b>Bold</b></button>
          <button class="btn" :aria-pressed="!!look?.italic" @click="emit('apply', { italic: !look?.italic })">
            <i>Italic</i>
          </button>
          <button class="btn" :aria-pressed="!!look?.border" @click="emit('apply', { border: !look?.border })">Border</button>
          <button class="btn" :aria-pressed="!!look?.wrap" @click="emit('apply', { wrap: !look?.wrap })">Wrap</button>
        </div>
        <label class="stack"
          >Number format
          <select
            class="select"
            :value="look?.format ?? ''"
            @change="emit('apply', { format: ($event.target as HTMLSelectElement).value as Style['format'] })"
          >
            <option disabled value="">Keep current format</option>
            <option value="general">General</option>
            <option value="number">Number · 1,234.00</option>
            <option value="currency">Currency · USD</option>
            <option value="percent">Percent · 12.50%</option>
            <option value="date">Date · YYYY-MM-DD</option>
          </select>
        </label>
        <p class="hint">Dates use Excel serial numbers. Text and codes keep their exact spelling.</p>
        <div class="row wrap">
          <button
            v-for="a of choices"
            class="btn align"
            :key="a"
            :aria-pressed="look?.align === a"
            @click="emit('apply', { align: a })"
          >
            {{ a }}
          </button>
        </div>
        <div class="row">
          <input type="color" aria-label="Fill colour" v-model="fill" /><button class="btn" @click="emit('apply', { fill })">
            Apply fill colour
          </button>
        </div>
        <div class="row">
          <input type="color" aria-label="Text colour" v-model="ink" /><button
            class="btn"
            @click="emit('apply', { colour: ink })"
          >
            Apply text colour
          </button>
        </div>
      </template>
    </fieldset>
  </SidePanel>
</template>
<style scoped>
.switch {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 5px;
}
.switch .btn {
  font-size: 13px;
  padding: 4px 3px;
  white-space: normal;
  line-height: 1.2;
}
.copy .btn {
  font-size: 12px;
}
.scale {
  height: 12px;
  border: 1px solid var(--line);
  border-radius: 4px;
}

fieldset .row.wrap {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
}
fieldset .row.wrap:has(.align) {
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
.align {
  padding: 0 6px;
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
button[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
  border-color: var(--action);
}
.align {
  text-transform: capitalize;
}
input[type='color'] {
  height: 32px;
  width: 40px;
  border: 1px solid var(--line);
  border-radius: var(--r-s);
  background: var(--panel);
}
</style>
