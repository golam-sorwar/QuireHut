<script setup lang="ts">
import { computed } from 'vue';
import type { CareFolder } from '@/bindings/CareFolder';
import type { CarePlan } from '@/bindings/CarePlan';
import { bytes } from '@/lib/format';
import { waitingCaches } from '@/lib/system-care/coverage';
import CareIcon from '../CareIcon.vue';
const props = defineProps<{ drive?: CareFolder | null; plans: (CarePlan | null | undefined)[] }>();
const waiting = computed(() => waitingCaches(...props.plans));
const locations = computed(() => props.drive?.rows.filter((r) => /cache|temporary files/i.test(r.name) && r.logical > 0) ?? []);
</script>
<template>
  <details v-if="locations.length || waiting.length" class="care-card" data-testid="sc-cache-coverage">
    <summary>What stays in place?</summary>
    <ul class="care-list">
      <li v-for="line in waiting" :key="line">{{ line }}</li>
      <li v-for="row in locations" :key="row.name">
        <CareIcon name="clean" /><span class="grow">{{ row.name }}</span>
        <span
          >{{ row.skipped || drive?.scanLimited ? 'At least ' : '' }}{{ bytes(row.allocated ?? row.logical) }}
          {{ row.allocated == null ? 'in files' : 'on disk' }}</span
        >
      </li>
    </ul>
    <p v-if="locations.length" class="hint">
      Space includes new, locked and app-managed files here. Only verified older files appear in the review. Manage the rest in
      the app that created them.
    </p>
  </details>
</template>
<style scoped>
img {
  width: 42px;
  height: 42px;
}
</style>
