<script setup lang="ts">
import { computed, ref } from 'vue';
import type { CareGroup } from '@/lib/system-care/sharedPlan';
import type { CareItem } from '@/bindings/CareItem';
import { savingSettings } from '@/lib/store';
import { bytes, plural } from '@/lib/format';
import CareIcon from './CareIcon.vue';
const props = defineProps<{ group: CareGroup; items: CareItem[]; icon: string; label: string; words: string }>();
const keys = defineModel<string[]>({ required: true });
defineEmits<{ toggle: []; ignore: [] }>();
/** The kept original of a copy belongs to the decision, so it shows without another click. */
const shown = ref(props.group.kind === 'copies');
const page = ref(0);
const last = computed(() => Math.max(0, Math.ceil(props.items.length / 80) - 1));
const here = computed(() => Math.min(page.value, last.value));
</script>
<template>
  <div class="group" :class="{ marked: group.picked }">
    <label>
      <input
        type="checkbox"
        data-testid="sc-check-item"
        :aria-label="'Select ' + group.name"
        :checked="group.selected"
        :indeterminate="!!group.picked && !group.selected"
        @change="$emit('toggle')"
      />
      <CareIcon :name="icon" />
      <span class="grow"
        ><strong>{{ group.name }}</strong
        ><span class="hint">{{ group.safety }} · {{ words }}</span></span
      >
      <strong class="size">{{ bytes(group.bytes) }}</strong>
    </label>
    <div class="more">
      <details :open="shown" @toggle="shown = ($event.target as HTMLDetailsElement).open">
        <summary>
          {{ plural(group.count, 'item')
          }}<template v-if="group.picked && !group.selected"> · {{ group.picked }} selected</template>
        </summary>
        <template v-if="shown">
          <p class="hint">{{ label }}. Untick what you want to keep.</p>
          <ul class="care-list" :aria-label="'Files of ' + group.name">
            <li v-for="item in items.slice(here * 80, here * 80 + 80)" :key="item.id">
              <label>
                <input v-model="keys" type="checkbox" :value="item.id" data-testid="sc-check-file" />
                <span class="grow"
                  ><bdi>{{ item.name }}</bdi>
                  <span v-if="item.keeper" class="hint" data-testid="sc-confirm-keeper"
                    >Keep <bdi>{{ item.keeper }}</bdi></span
                  ></span
                >
                {{ bytes(item.bytes) }}
              </label>
            </li>
          </ul>
          <div v-if="last" class="care-actions">
            <button type="button" class="btn" :disabled="!here" @click="page = here - 1">Previous</button>
            Page {{ here + 1 }} of {{ last + 1 }}
            <button type="button" class="btn" :disabled="here === last" @click="page = here + 1">Next</button>
          </div>
        </template>
      </details>
      <button
        v-if="group.kind !== 'leftovers'"
        type="button"
        class="btn quiet"
        data-testid="sc-always-leave"
        :aria-label="'Always leave ' + group.name"
        :disabled="!!savingSettings"
        @click="$emit('ignore')"
      >
        Always leave this
      </button>
    </div>
  </div>
</template>
<style scoped>
.group {
  display: grid;
  gap: 6px;
  background: var(--panel);
  border: 1px solid var(--line);
  padding: 12px 16px;
  border-radius: 20px;
}
.group.marked {
  border-color: var(--mint);
  box-shadow: inset 0 0 0 1px var(--mint);
}
label {
  display: flex;
  align-items: center;
  gap: 12px;
  cursor: pointer;
  min-width: 0;
}
.group > label img {
  width: clamp(34px, 3.4cqw, 50px);
}
.group > label strong {
  font-size: 16px;
}
.size {
  white-space: nowrap;
}
.grow {
  overflow-wrap: anywhere;
}
label .hint {
  display: block;
}
input {
  width: 20px;
  height: 20px;
  flex: none;
}
.more {
  display: flex;
  align-items: start;
  gap: 8px;
  padding-left: 32px;
}
.more details {
  flex: 1;
  min-width: 0;
}
.more > .btn {
  padding-block: 2px;
  min-height: 28px;
}
summary {
  cursor: pointer;
  width: fit-content;
  padding: 3px 0;
}
.care-list {
  max-height: 34cqh;
  overflow: auto;
}
.care-list label {
  flex: 1;
}
</style>
