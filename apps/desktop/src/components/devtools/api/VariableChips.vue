<script setup lang="ts">
import { computed } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { readyRequest, usedVariables } from './request';
import { useSession } from './session';
/** The variables that this request uses, with their values. A press leads to where the value is entered. */
const { project, selected, active, environment, credentials, captures, ready, editVariable } = useSession();
const chips = computed(() => {
  const kept = captures.value.get(environment.value);
  const names = usedVariables(
    readyRequest(project.value, selected.value),
    active.value.variables.filter((f) => !kept?.has(f.name.trim())),
  );
  if (!names.length) return [];
  const own = new Map(active.value.variables.map((f) => [f.name.trim(), f]));
  return names.map((name) => {
    const field = own.get(name);
    if (field?.kind === 'secret') return { name, secret: true, value: credentials.get(field) ? 'Hidden' : '' };
    // A captured value takes the place of the written one while the project is open.
    if (kept?.has(name)) return { name, secret: true, value: 'From an answer' };
    return { name, secret: false, value: field?.value ?? '' };
  });
});
const others = computed(() => ready.value.missing.filter((name) => !chips.value.some((c) => c.name === name)));
</script>
<template>
  <!-- The marked names below say the same to people who see them. -->
  <p v-if="ready.missing.length" :class="others.length ? 'problem' : 'sr'" role="status">
    Enter {{ ready.missing.join(', ') }} in {{ others.length ? 'Variables or the marked secret fields' : 'Variables' }}.
  </p>
  <div v-if="chips.length" class="list" role="group" aria-label="Variables in this request">
    <button
      v-for="chip in chips"
      :key="chip.name"
      type="button"
      class="used"
      :class="{ missing: !chip.value }"
      :title="chip.value ? chip.name + ' · ' + chip.value : 'Enter a value for ' + chip.name"
      :aria-label="chip.value ? chip.name + ', ' + chip.value : 'Enter a value for ' + chip.name"
      @click="editVariable(chip.name)"
    >
      <AppIcon v-if="!chip.value || chip.secret" :name="chip.value ? 'lock' : 'warning'" :size="14" />
      <b class="clip">{{ chip.name }}</b><span class="clip">{{ chip.value || 'Enter a value' }}</span>
    </button>
  </div>
</template>
<style scoped>
.list {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  gap: 4px 8px;
  max-height: 64px;
  padding: 0 16px 8px;
  overflow: auto;
}
.used {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  max-width: 100%;
  min-height: 24px;
  padding: 0 8px;
  color: var(--muted);
  background: none;
  border: 1px solid var(--line);
  border-radius: 12px;
  font-size: 12px;
  cursor: pointer;
}
.used b {
  flex: 0 1 auto;
  max-width: 160px;
  color: var(--accent);
  font-weight: 600;
}
.used span {
  max-width: 240px;
}
.used svg {
  flex: none;
}
.used:hover {
  background: var(--sunken);
}
.missing,
.missing b {
  color: var(--warn);
}
.missing {
  border-color: currentColor;
}
</style>
