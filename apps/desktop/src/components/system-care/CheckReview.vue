<script setup lang="ts">
import { computed, markRaw, ref, watch } from 'vue';
import type { CarePlan } from '@/bindings/CarePlan';
import { groups, keyFor, protectedSource, type eligibleRows, type PlanKind, type Safety } from '@/lib/system-care/check';
import { coverageGaps, incomplete } from '@/lib/system-care/coverage';
import { savingSettings, settings } from '@/lib/store';
import { bytes, exact, plural } from '@/lib/format';
import AppIcon from '@/components/AppIcon.vue';
const props = defineProps<{ mode: PlanKind; plan: CarePlan | null; rows: ReturnType<typeof eligibleRows> }>();
const keys = defineModel<string[]>({ required: true });
defineEmits<{ ignore: [source: string] }>();
const page = ref(0);
const query = ref('');
const sort = ref('size');
const group = ref('');
const focus = ref('');
const here = computed(() => props.rows.filter((row) => row.kind === props.mode));
const sources = computed(() => {
  const byName = new Map<string, { name: string; size: number; safety: Safety | 'Review individually' }>();
  for (const { item, safety } of here.value) {
    const name = item.source;
    const source = byName.get(name);
    if (!source) byName.set(name, { name, size: item.bytes, safety });
    else {
      source.size += item.bytes;
      if (source.safety !== safety) source.safety = 'Review individually';
    }
  }
  return [...byName.values()].sort((a, b) => b.size - a.size);
});
const items = computed(() => {
  const search = query.value.toLowerCase().trim();
  const source = group.value;
  const bySize = sort.value === 'size';
  return here.value
    .filter(
      ({ item }) =>
        (!source || source === item.source) && (!search || (item.name + ' ' + item.source).toLowerCase().includes(search)),
    )
    .sort(({ item: a }, { item: b }) => (bySize ? b.bytes - a.bytes : a.modified - b.modified));
});
watch(items, () => {
  page.value = 0;
  focus.value = '';
});
const shown = computed(() => items.value.slice(page.value * 80, page.value * 80 + 80));
const current = computed(() => shown.value.find((r) => r.item.id === focus.value) ?? shown.value[0]);
const ignored = computed(() => current.value && protectedSource(current.value.item.source, settings.careIgnored));
const gaps = computed(() => coverageGaps(props.plan));
const visible = computed(() => shown.value.filter((r) => r.allowed).map((r) => r.item.id));
// Each change replaces the set. Checkbox bindings need not traverse it for every visible file.
const selected = computed<Set<string>>({
  get: () => markRaw(new Set(keys.value)),
  set: (ids: Set<string>) => (keys.value = [...ids]),
});
const all = computed(() => !!visible.value.length && visible.value.every((id) => selected.value.has(id)));
function toggle() {
  const ids = new Set(visible.value);
  const others = keys.value.filter((id) => !ids.has(id));
  keys.value = all.value ? others : [...others, ...visible.value];
}
</script>
<template>
  <div v-if="plan === null" class="care-note" role="status">Could not check these files. Go back to results and check again.</div>
  <template v-else>
    <div v-if="mode === 'privacy'" class="care-note">
      Page cache files at least seven days old. A packed cache moves as a whole, including newer files. Only this device.
      Passwords, open tabs, cookies and history stay in place. Quit browsers first.
    </div>
    <details v-if="gaps.length" class="coverage">
      <summary>Not fully checked · See why</summary>
      <template v-for="gap in gaps" :key="gap.state">
        <p v-for="(row, index) in gap.rows" :key="index">
          <bdi>{{ row.name }}</bdi> · {{ gap.title }}. {{ row.words }}
        </p>
      </template>
    </details>
    <p v-if="plan.skipped" class="hint">{{ plural(plan.skipped, 'item') }} skipped, including recent or unverified files.</p>
    <p v-if="!here.length" class="care-note" role="status">
      {{ incomplete(plan) ? 'No files to review in the part checked.' : 'No matching files in this check.' }}
    </p>
    <div v-else class="review">
      <aside class="groups care-card">
        <h3>Sources</h3>
        <button type="button" class="source" :aria-pressed="!group" @click="group = ''">All sources</button>
        <button
          type="button"
          class="source"
          v-for="s in sources"
          :key="s.name"
          :aria-pressed="group === s.name"
          @click="group = s.name"
        >
          <bdi>{{ s.name }}</bdi><span class="hint">{{ bytes(s.size) }} · {{ s.safety }}</span>
        </button>
      </aside>
      <section class="care-card">
        <div class="care-actions">
          <input v-model="query" type="search" class="input grow" aria-label="Search cache files" placeholder="Search" />
          <select class="select" v-model="sort" aria-label="Sort cache files">
            <option value="size">Largest</option>
            <option value="age">Oldest</option>
          </select>
        </div>
        <div class="care-actions">
          <span class="hint grow">{{ plural(items.length, 'item') }}</span>
          <button type="button" class="btn quiet" :disabled="!visible.length" @click="toggle">
            {{ all ? 'Clear shown' : 'Select shown' }}
          </button>
        </div>
        <div v-if="items.length > 80" class="care-actions">
          <button class="btn" :disabled="page === 0" @click="page--">Previous</button> Page {{ page + 1 }} of
          {{ Math.ceil(items.length / 80) }}
          <button class="btn" :disabled="(page + 1) * 80 >= items.length" @click="page++">Next</button>
        </div>
        <ul class="care-list scroll" aria-label="Reviewed cache files">
          <li v-for="row in shown" :key="row.item.id" :class="{ pointed: row === current }">
            <input
              type="checkbox"
              v-model="selected"
              :value="row.item.id"
              :aria-label="'Select ' + row.item.source + ' ' + row.item.name"
              :disabled="!row.allowed"
              data-testid="sc-check-item"
              @focus="focus = row.item.id"
            />
            <button type="button" class="source grow" @click="focus = row.item.id" :aria-pressed="row === current">
              <bdi>{{ row.item.source }}</bdi><span class="hint">{{ row.item.name }} · {{ bytes(row.item.bytes) }}</span>
            </button>
          </li>
        </ul>
      </section>
      <aside v-if="current" class="care-card why">
        <h3>Why is this here?</h3>
        <p class="row"><AppIcon :name="groups[current.safety]" :size="18" />{{ current.safety }}</p>
        <p>
          <bdi>{{ current.item.source }}</bdi> · {{ exact(current.item.bytes) }}
        </p>
        <span class="hint">{{
          current.item.modified ? 'Changed ' + new Date(current.item.modified).toLocaleDateString() : 'Date unknown'
        }}</span>
        <p v-if="ignored">You chose to leave this source in place. You can change that in the ignore list.</p>
        <p v-else>{{ current.item.decision?.reason || 'QuireHut couldn’t verify this item. Leave it in place.' }}</p>
        <p v-if="current.item.keeper">
          Keep <bdi>{{ current.item.keeper }}</bdi>.
        </p>
        <p v-if="current.allowed && current.item.decision">
          <template v-if="current.item.decision.reversible">You can undo the move while Recovery holds the files.</template>
          <template v-else>QuireHut cannot undo this change.</template>
          <template v-if="current.item.decision.destination === 'trash'"> You can send them to the Trash later.</template>
        </p>
        <button
          v-if="mode !== 'leftovers' && !ignored"
          class="btn"
          type="button"
          :disabled="!!savingSettings"
          data-testid="sc-always-leave"
          @click="$emit('ignore', current.item.source)"
        >
          <AppIcon name="shield" :size="16" />Always leave this
        </button>
        <p v-if="mode !== 'leftovers'" class="hint">
          Applies to all files from <bdi>{{ keyFor(current.item.source) }}</bdi>.
        </p>
      </aside>
    </div>
  </template>
</template>
<style scoped>
.review {
  display: grid;
  grid-template-columns: minmax(170px, 0.8fr) minmax(300px, 1.55fr) minmax(195px, 1fr);
  gap: 12px;
}
.scroll,
.groups {
  max-height: clamp(175px, 35vh, 420px);
  overflow: auto;
}
.groups {
  max-height: clamp(260px, 48vh, 540px);
}
.source {
  display: grid;
  text-align: left;
  gap: 4px;
  padding: 8px;
  color: var(--ink);
  border-radius: var(--r);
  cursor: pointer;
  font-size: 14px;
  min-width: 0;
}
.source:hover,
.source[aria-pressed='true'] {
  background: var(--tint);
  color: var(--tint-ink);
}
.care-list > li {
  flex-wrap: nowrap;
  padding: 3px 6px;
}
.why p {
  font-size: 14px;
  line-height: 1.45;
}
.coverage {
  font-size: 13px;
}
.coverage,
.why,
.source {
  overflow-wrap: anywhere;
}
summary {
  cursor: pointer;
  color: var(--action);
}
input[type='search'] {
  min-width: 100px;
  width: 50%;
}
@container (max-width:800px) {
  .review {
    grid-template-columns: 1fr 1.7fr;
  }
  .why {
    grid-column: 1/-1;
  }
}
@container (max-width:590px) {
  .review {
    grid-template-columns: 1fr;
  }
}
</style>
