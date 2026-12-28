<script setup lang="ts">
import { onMounted, useTemplateRef } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ApiAccess from './ApiAccess.vue';
import FieldList from './FieldList.vue';
import { useSession } from './session';
/** The environments with their variables, and which servers may be contacted. */
const { project, active, environment, credentials, captures, wanted, addEnvironment, removeEnvironment } = useSession();
const details = useTemplateRef<HTMLElement>('details');
onMounted(() => {
  if (wanted.value >= 0) details.value?.querySelectorAll('.field-pair')[wanted.value]?.querySelectorAll('input')[1]?.focus();
  wanted.value = -1;
});
</script>
<template>
  <section class="environments" aria-label="Environments">
    <aside class="names scroll" aria-label="Environment list">
      <div class="line top">
        <strong class="grow clip">Environments</strong>
        <button class="btn quiet" type="button" title="Add environment" aria-label="Add environment" @click="addEnvironment">
          <AppIcon name="plus" :size="18" />
        </button>
      </div>
      <button
        v-for="(item, index) in project.environments"
        :key="index"
        type="button"
        class="branch"
        :aria-pressed="environment === index"
        @click="environment = index"
      >
        <AppIcon :name="item.protected ? 'lock' : 'braces'" :size="16" /><span class="clip">{{ item.name || 'Untitled' }}</span
        ><span class="count">{{ item.variables.length }}</span>
      </button>
    </aside>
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
<style scoped src="./parts.css"></style>
<style scoped>
.environments {
  display: flex;
  flex: 1;
  min-width: 0;
  container: editor / inline-size;
}
.names {
  flex: 0 0 236px;
  padding: 8px;
  border-right: 1px solid var(--line);
}
.top {
  padding: 0 0 4px 8px;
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
@container editor (max-width: 620px) {
  .names {
    flex-basis: 168px;
  }
}
@container editor (max-width: 440px) {
  .names {
    flex-basis: 144px;
    padding: 8px 4px;
  }
}
</style>
