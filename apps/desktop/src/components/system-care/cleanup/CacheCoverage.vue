<script setup lang="ts">
import { reviewAccess } from '@/lib/system-care/review';
import { computed, inject } from 'vue';
import type { CareFolder } from '@/bindings/CareFolder';
import type { CarePlan } from '@/bindings/CarePlan';
import { bytes } from '@/lib/format';
import { incomplete, places } from '@/lib/system-care/coverage';
import CareIcon from '../CareIcon.vue';
const props = defineProps<{ drive?: CareFolder | null; plans: (CarePlan | null | undefined)[] }>();
const permissions = inject(reviewAccess, null);
const groups = computed(() => places(...props.plans));
const partial = computed(() => props.plans.some(incomplete));
// An OS denial is not an invitation to turn on a wider check.
const choices = computed(() => {
  const sources = props.plans.flatMap((plan) => plan?.sources ?? []).filter((s) => s.status === 'Permission needed');
  return new Set(sources.map((s) => (s.name === 'Projects and installers' ? 'folders' : 'protected')));
});
const locations = computed(() => props.drive?.rows.filter((r) => /cache|temporary files/i.test(r.name) && r.logical > 0) ?? []);
</script>
<template>
  <details v-if="partial || locations.length || groups.length" class="care-card" data-testid="sc-cache-coverage">
    <summary>
      {{ partial ? 'Not fully checked · See locations and reasons' : 'What was checked and what stays in place?' }}
    </summary>
    <p v-if="plans.some((plan) => !plan)" class="hint">A check returned no result. You can recheck it separately.</p>
    <section v-for="g in groups" :key="g.state" :data-state="g.state">
      <h3>{{ g.title }}</h3>
      <div v-if="g.state === 'access' && permissions && choices.size" class="care-actions">
        <button v-if="choices.has('folders')" type="button" class="btn quiet" @click="permissions('folders')">
          Review folder access
        </button>
        <button v-if="choices.has('protected')" type="button" class="btn quiet" @click="permissions('protected')">
          Review protected app data
        </button>
      </div>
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
      <h3>Space measured in these folders</h3>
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
        These totals can include new, locked and app-managed files. They are not extra space to add to the review. Manage
        unverified caches in the app that created them.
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
