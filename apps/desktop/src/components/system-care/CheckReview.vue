<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { CarePlan } from '@/bindings/CarePlan';
import { groups, keyFor, total, type eligibleRows, type PlanKind } from '@/lib/system-care/check';
import { consequence, download } from '@/lib/system-care/cleanup/impact';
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
const sources = computed(() =>
  [...new Set(here.value.map((row) => row.item.source))]
    .map((name) => {
      const rows = here.value.filter((row) => row.item.source === name);
      return { name, size: total(rows.map((r) => r.item)), safety: rows[0]!.safety };
    })
    .sort((a, b) => b.size - a.size),
);
const items = computed(() =>
  here.value
    .filter(
      ({ item }) =>
        (!group.value || group.value === item.source) &&
        (item.name + ' ' + item.source).toLowerCase().includes(query.value.toLowerCase().trim()),
    )
    .sort(({ item: a }, { item: b }) => (sort.value === 'size' ? b.bytes - a.bytes : a.modified - b.modified)),
);
watch(items, () => {
  page.value = 0;
  focus.value = '';
});
const current = computed(() => items.value.find((r) => r.item.id === focus.value) ?? items.value[0]);
const covered = computed(() => props.plan?.sources.filter((s) => !['Missing', 'Checked'].includes(s.status)) ?? []);
const visible = computed(() => items.value.filter((r) => r.allowed).map((r) => r.item.id));
const selected = computed(() => new Set(keys.value));
const all = computed(() => !!visible.value.length && visible.value.every((id) => selected.value.has(id)));
function toggle() {
  const shown = new Set(visible.value);
  const others = keys.value.filter((id) => !shown.has(id));
  keys.value = all.value ? others : [...others, ...visible.value];
}
</script>
<template>
  <div v-if="plan === null" class="care-note" role="status">
    Could not check these caches. Go back to results and check again.
  </div>
  <template v-else>
    <div v-if="mode === 'privacy'" class="care-note">
      Page cache at least seven days old · Only this device. Passwords, open tabs, cookies and history stay in place. Quit
      browsers first.
    </div>
    <details v-if="covered.length || plan.limited || plan.skipped" class="coverage">
      <summary>What could not be checked?</summary>
      <p v-if="plan.limited">Only part of these locations was checked. Review another batch after moving files.</p>
      <p v-if="plan.skipped">{{ plural(plan.skipped, 'item') }} skipped, including recent or unverified files.</p>
      <p v-for="source in covered" :key="source.name">{{ source.name }} · {{ source.status }}</p>
    </details>
    <p v-if="!here.length" class="care-note">
      {{
        covered.length || plan.limited
          ? 'No eligible files in the locations checked.'
          : 'Nothing to clean here. That is a good result.'
      }}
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
          <li v-for="row in items.slice(page * 80, page * 80 + 80)" :key="row.item.id" :class="{ pointed: row === current }">
            <input
              type="checkbox"
              v-model="keys"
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
        <p>
          {{
            download(current.item.source)
              ? 'A package download. Keep it if you work offline. It may be unavailable later.'
              : mode === 'privacy'
                ? 'A local page resource. Pages may need to download it again.'
                : mode === 'copies'
                  ? 'The contents matched. Keep ' + (current.item.keeper ?? 'the chosen original') + '.'
                  : mode === 'project'
                    ? 'A build tool made this file. Your next build may take longer. Stop builds before moving it.'
                    : mode === 'folders'
                      ? consequence(current.item.source, false, false)
                      : mode === 'leftovers'
                        ? 'A removed app used this cache. Keep it if you plan to reinstall.'
                        : current.safety === 'Rebuilds itself'
                          ? 'The editor can compile these scripts again.'
                          : 'The original picture may be missing. Its preview stays protected.'
          }}
        </p>
        <p v-if="current.allowed">
          Undo in Safety Net.
          {{
            mode === 'cleanup' || mode === 'privacy'
              ? 'Deleting the held copy ends undo.'
              : 'After review, you can restore these files or move them to Trash.'
          }}
        </p>
        <button
          v-if="mode !== 'leftovers' && !settings.careIgnored.includes(keyFor(current.item.source))"
          class="btn"
          type="button"
          :disabled="!!savingSettings"
          data-testid="sc-always-leave"
          @click="$emit('ignore', current.item.source)"
        >
          <AppIcon name="shield" :size="16" />Always leave this
        </button>
        <p class="hint">Applies to all files from {{ keyFor(current.item.source) }}.</p>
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
