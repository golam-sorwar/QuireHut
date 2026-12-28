<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import { useSession } from './session';
/** The chosen environment, and a quick look at what is in it. */
const { project, active, environment, credentials, captures, show } = useSession();
const kept = computed(() => [...(captures.value.get(environment.value)?.keys() ?? [])]);
</script>
<template>
  <span class="environment">
    <select v-model="environment" class="select" aria-label="Environment" title="Environment">
      <option v-for="(item, index) in project.environments" :key="index" :value="index">{{ item.name || 'Untitled' }}</option>
    </select>
    <DropMenu label="Look at variables" icon="braces">
      <template #default="{ close }">
        <div class="peek">
          <strong>{{ active.name || 'Untitled' }}</strong>
          <p v-if="!active.variables.length && !kept.length" class="muted">No variables yet.</p>
          <dl v-else>
            <template v-for="(field, i) in active.variables" :key="i">
              <dt class="clip" :title="field.name">{{ field.name || 'Untitled' }}</dt>
              <dd v-if="field.kind === 'secret'" class="muted">
                <AppIcon name="lock" :size="14" />{{ credentials.get(field) ? 'Hidden' : 'Not entered' }}
              </dd>
              <dd v-else class="clip" :class="{ muted: !field.value }" :title="field.value">{{ field.value || 'Empty' }}</dd>
            </template>
            <template v-for="name in kept" :key="'kept ' + name">
              <dt class="clip" :title="name">{{ name }}</dt>
              <dd class="muted">Kept from an answer</dd>
            </template>
          </dl>
          <button
            type="button"
            class="btn"
            @click="
              close();
              show('environments');
            "
          >
            <AppIcon name="pen" :size="16" />Edit variables
          </button>
        </div>
      </template>
    </DropMenu>
  </span>
</template>
<style scoped>
.environment {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 2px;
}
.select {
  width: auto;
  max-width: 150px;
  height: 32px;
  padding: 4px 26px 4px 8px;
  border-color: var(--line);
  font-size: 13px;
}
.environment :deep(.drop) {
  min-height: 32px;
  padding: 0 6px;
}
.peek {
  display: grid;
  gap: 12px;
  width: min(320px, 80vw);
}
dl {
  display: grid;
  grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
  gap: 6px 12px;
  max-height: 40vh;
  margin: 0;
  overflow: auto;
}
dt {
  font-weight: 600;
}
dd {
  margin: 0;
}
dd:not(.clip) {
  display: flex;
  align-items: center;
  gap: 4px;
}
.btn {
  justify-self: start;
}
@container (max-width: 640px) {
  .select {
    max-width: 110px;
  }
}
</style>
