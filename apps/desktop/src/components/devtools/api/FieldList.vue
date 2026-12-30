<script setup lang="ts">
import { nextTick, ref } from 'vue';
import type { ApiField } from '@/bindings/ApiField';
import AppIcon from '@/components/AppIcon.vue';
import { ordinaryFilter } from './credentials';
import { sensitive, type Secrets } from './request';

const props = defineProps<{ fields: ApiField[]; label: string; secrets: Secrets }>();
const rows = ref<HTMLElement>();
function input(event: Event) {
  return (event.target as HTMLInputElement).value;
}
const privateName = (name: string) => sensitive(name) && !(props.label === 'Parameter' && ordinaryFilter(name));
function rename(field: ApiField, index: number, event: Event) {
  field.name = input(event);
  if (field.kind === 'plain' && privateName(field.name)) toggle(field, index);
}
function change(field: ApiField, event: Event) {
  if (field.kind === 'plain') field.value = input(event);
  else props.secrets.set(field, input(event));
}
function toggle(field: ApiField, index: number) {
  // Never bring a credential back into a plain input or project when unchecking Secret.
  if (field.kind === 'secret') {
    props.secrets.delete(field);
    props.fields[index] = { kind: 'plain', name: field.name, value: '' };
  } else {
    const replacement: ApiField = { kind: 'secret', name: field.name };
    if (field.value) props.secrets.set(replacement, field.value);
    props.fields[index] = replacement;
  }
}
function remove(field: ApiField, index: number) {
  props.secrets.delete(field);
  props.fields.splice(index, 1);
}
async function add() {
  props.fields.push({ kind: 'plain', name: '', value: '' });
  await nextTick();
  rows.value?.querySelector<HTMLInputElement>('.field-pair:last-child input')?.focus();
}
</script>
<template>
  <div ref="rows" class="pairs">
    <div v-for="(field, index) in fields" :key="index" class="field-pair">
      <input
        class="input"
        placeholder="Name"
        :aria-label="label + ' ' + (index + 1) + ' name'"
        :value="field.name"
        @input="rename(field, index, $event)"
        autocomplete="off"
        spellcheck="false"
      />
      <input
        class="input"
        :aria-label="label + ' ' + (index + 1) + ' value'"
        :type="field.kind === 'secret' ? 'password' : 'text'"
        :placeholder="field.kind === 'secret' ? 'For this session only' : 'Value'"
        :value="field.kind === 'secret' ? (secrets.get(field) ?? '') : field.value"
        @input="change(field, $event)"
        :autocomplete="field.kind === 'secret' ? 'new-password' : 'off'"
        spellcheck="false"
      />
      <label class="secret"
        ><input
          type="checkbox"
          :aria-label="label + ' ' + (index + 1) + ' secret'"
          :checked="field.kind === 'secret'"
          :disabled="privateName(field.name)"
          @change="toggle(field, index)"
        />
        Secret</label
      >
      <button
        class="btn quiet"
        type="button"
        :aria-label="'Remove ' + label.toLowerCase() + ' ' + (index + 1)"
        @click="remove(field, index)"
      >
        <AppIcon name="trash" :size="16" />
      </button>
    </div>
  </div>
  <div class="row wrap">
    <button class="btn" type="button" @click="add"><AppIcon name="plus" :size="16" />Add {{ label.toLowerCase() }}</button>
    <p v-if="fields.some((f) => f.kind === 'secret')" class="hint">
      Secret values stay in this session and are omitted from copies.
    </p>
  </div>
</template>
<style scoped>
.pairs {
  display: grid;
  gap: 8px;
  min-width: 0;
}
.pairs:empty {
  display: none;
}
.field-pair {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1.5fr) auto auto;
  gap: 8px;
  align-items: center;
}
.secret {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 13px;
}
.wrap {
  flex-wrap: wrap;
}
.input {
  width: 100%;
  min-width: 0;
}
@container editor (max-width:430px) {
  .field-pair {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .field-pair .input {
    grid-column: 1/-1;
  }
}
</style>
