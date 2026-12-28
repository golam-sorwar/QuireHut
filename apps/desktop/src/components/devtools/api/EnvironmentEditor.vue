<script setup lang="ts">
import AppIcon from '@/components/AppIcon.vue';
import ApiAccess from './ApiAccess.vue';
import FieldList from './FieldList.vue';
import { useSession } from './session';
/** The variables of the chosen environment, and which servers may be contacted. */
const { project, active, environment, credentials, captures, addEnvironment, removeEnvironment } = useSession();
</script>
<template>
  <div class="line">
    <input v-model="active.name" class="input grow" aria-label="Environment name" autocomplete="off" />
    <button type="button" class="btn" @click="addEnvironment">Add environment</button>
    <button
      type="button"
      class="btn quiet"
      :disabled="project.environments.length < 2"
      aria-label="Remove environment"
      @click="removeEnvironment"
    >
      <AppIcon name="trash" :size="16" />
    </button>
  </div>
  <label><input type="checkbox" v-model="active.protected" aria-label="Protected environment" /> Protect this environment</label>
  <p class="hint">Confirm before sending POST, PUT, PATCH or DELETE requests.</p>
  <FieldList :fields="active.variables" label="Variable" :secrets="credentials" />
  <ApiAccess />
  <p v-if="captures.get(environment)?.size" class="hint">
    Available from answers · {{ [...captures.get(environment)!.keys()].join(', ') }}
  </p>
</template>
<style scoped src="./parts.css"></style>
