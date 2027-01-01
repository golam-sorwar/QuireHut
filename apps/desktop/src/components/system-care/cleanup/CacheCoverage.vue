<script setup lang="ts">
import { reviewAccess } from '@/lib/system-care/review';
import { computed, inject } from 'vue';
import type { CareFolder } from '@/bindings/CareFolder';
import type { CarePlan } from '@/bindings/CarePlan';
import { bytes } from '@/lib/format';
import { places } from '@/lib/system-care/coverage';
import CareIcon from '../CareIcon.vue';
const props = defineProps<{ drive?: CareFolder | null; plans: (CarePlan | null | undefined)[] }>();
const permissions = inject(reviewAccess, null);
const groups = computed(() => places(...props.plans));
const locations = computed(() => props.drive?.rows.filter((r) => /cache|temporary files/i.test(r.name) && r.logical > 0) ?? []);
</script>
<template>
  <details v-if="locations.length || groups.length" class="care-card" data-testid="sc-cache-coverage">
    <summary>What stays in place, and why?</summary>
    <section v-for="g in groups" :key="g.state" :data-state="g.state">
      <h3>{{ g.title }}</h3>
      <button v-if="g.state === 'access' && permissions" type="button" class="btn quiet" @click="permissions()">
        Review permissions
      </button>
      <ul class="care-list">
        <li v-for="(row, i) in g.rows" :key="i">
          <span class="grow"
            ><bdi>{{ row.name }}</bdi
            ><span class="hint">{{ row.words }}</span></span
          >
          <span v-if="row.bytes">{{ row.bytes }}</span>
        </li>
      </ul>
    </section>
    <section v-if="locations.length">
      <h3>Everything in these folders</h3>
      <ul class="care-list">
        <li v-for="row in locations" :key="row.name">
          <CareIcon name="clean" /><span class="grow">{{ row.name }}</span>
          <span
            >{{ row.skipped || drive?.scanLimited ? 'At least ' : '' }}{{ bytes(row.allocated ?? row.logical) }}
            {{ row.allocated == null ? 'in files' : 'on disk' }}</span
          >
        </li>
      </ul>
      <p class="hint">
        Space includes new, locked and app-managed files here. Only verified older files appear in the review. Manage the rest in
        the app that created them.
      </p>
    </section>
  </details>
</template>
<style scoped>
img {
  width: 42px;
  height: 42px;
}
summary {
  cursor: pointer;
}
section {
  margin-top: 12px;
}
.grow {
  overflow-wrap: anywhere;
}
.grow .hint {
  display: block;
}
</style>
