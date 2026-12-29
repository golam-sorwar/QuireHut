<script setup lang="ts">
import { computed, onMounted, ref, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ApiAccess from './ApiAccess.vue';
import AreaList from './AreaList.vue';
import FieldList from './FieldList.vue';
import { useSession } from './session';
/** The environments with their variables, and which servers may be contacted. */
const { project, active, environment, credentials, captures, wanted, addEnvironment, removeEnvironment } = useSession();
const query = ref('');
const found = computed(() => {
  const words = query.value.trim().toLowerCase();
  return project.value.environments
    .map((item, index) => ({ item, index }))
    .filter(({ item }) => [item.name, ...item.variables.map((v) => v.name)].join(' ').toLowerCase().includes(words));
});
function add() {
  query.value = '';
  addEnvironment();
}
const details = useTemplateRef<HTMLElement>('details');
onMounted(() => {
  if (wanted.value >= 0) details.value?.querySelectorAll('.field-pair')[wanted.value]?.querySelectorAll('input')[1]?.focus();
  wanted.value = -1;
});
</script>
<template>
  <section class="environments" aria-label="Environments">
    <AreaList
      v-model:query="query"
      title="Environments"
      label="Environment list"
      search="Search environments"
      add="Add environment"
      empty="No environments yet"
      :total="project.environments.length"
      :found="found.length"
      :chosen="environment"
      @add="add"
    >
      <button
        v-for="{ item, index } in found"
        :key="index"
        type="button"
        class="branch"
        :aria-pressed="environment === index"
        @click="environment = index"
      >
        <AppIcon :name="item.protected ? 'lock' : 'braces'" :size="16" /><span class="clip">{{ item.name || 'Untitled' }}</span
        ><span class="count">{{ item.variables.length }}</span>
      </button>
    </AreaList>
    <div ref="details" class="details scroll">
      <div class="line">
        <input v-model="active.name" class="input grow" aria-label="Environment name" autocomplete="off" />
        <button
          type="button"
          class="btn quiet"
          :disabled="project.environments.length < 2"
          title="Remove environment"
          aria-label="Remove environment"
          @click="removeEnvironment"
        >
          <AppIcon name="trash" :size="18" />
        </button>
      </div>
      <h3>Variables</h3>
      <FieldList :key="environment" :fields="active.variables" label="Variable" :secrets="credentials" />
      <p v-if="captures.get(environment)?.size" class="hint">
        Available from answers · {{ [...captures.get(environment)!.keys()].join(', ') }}
      </p>
      <h3>Safety</h3>
      <label class="line"
        ><input type="checkbox" v-model="active.protected" aria-label="Protected environment" /><span class="grow"
          >Ask before sending POST, PUT, PATCH or DELETE</span
        ></label
      >
      <ApiAccess />
    </div>
  </section>
</template>
<style scoped>
.environments {
  display: flex;
  flex: 1;
  min-width: 0;
  container: editor / inline-size;
}
.details {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
  padding: 16px;
}
.details > * {
  width: 100%;
  max-width: 760px;
}
h3 {
  margin: 8px 0 0;
  font-size: 14px;
}
.line > input[type='checkbox'] {
  flex: none;
}
</style>
