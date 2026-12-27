<script setup lang="ts">
import { reviewAccess } from '@/lib/system-care/review';
import { computed, inject } from 'vue';
import type { CareFolder } from '@/bindings/CareFolder';
import type { CarePlan } from '@/bindings/CarePlan';
import { bytes } from '@/lib/format';
import { waitingCaches } from '@/lib/system-care/coverage';
import CareIcon from '../CareIcon.vue';
const props = defineProps<{ drive?: CareFolder | null; plans: (CarePlan | null | undefined)[] }>();
const permissions = inject(reviewAccess, null);
const blocked = computed(() =>
  props.plans.some((p) => p?.sources.some((s) => s.status === 'Permission needed' || s.status === 'Not allowed')),
);
const waiting = computed(() => waitingCaches(...props.plans));
const locations = computed(() => props.drive?.rows.filter((r) => /cache|temporary files/i.test(r.name) && r.logical > 0) ?? []);
</script>
<template>
  <details v-if="blocked || locations.length || waiting.length" class="care-card" data-testid="sc-cache-coverage">
    <summary>What stays in place?</summary>
    <p v-if="blocked">
      Some folders need access. You can leave them out.
      <button v-if="permissions" type="button" class="btn quiet" @click="permissions()">Review permissions</button>
    </p>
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
