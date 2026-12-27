<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import NativeAppIcon from '@/components/system-care/NativeAppIcon.vue';
import { plural } from '@/lib/format';
import { compareApps, comparisonLimit } from '@/lib/system-care/apps/insights';
import { evidence, matchingEntries, scope, type Finding, type Scope } from '@/lib/system-care/apps/inventory';

const props = defineProps<{ rows: Finding[]; disabled: boolean; gaps: number }>();
const emit = defineEmits<{ inspect: [id: number] }>();
const ids = ref<number[]>([]);
const area = ref<Scope>('all');
const query = ref('');
const page = ref(0);
const pageSize = 10;
const shown = ref(6);
const applications = computed(() => matchingEntries(props.rows, query.value, 'app', area.value));
const visible = computed(() => applications.value.slice(page.value * pageSize, (page.value + 1) * pageSize));
const comparison = computed(() => compareApps(props.rows, ids.value));
watch([query, area], () => {
  page.value = 0;
});
watch(
  [area, () => props.rows],
  () => {
    ids.value = [];
  },
  { flush: 'sync' },
);
watch(ids, () => {
  shown.value = 6;
});
function toggle(row: Finding) {
  if (props.disabled || !row.current || row.source.kind !== 'app') return;
  if (ids.value.includes(row.id)) ids.value = ids.value.filter((id) => id !== row.id);
  else if (ids.value.length < comparisonLimit) ids.value = [...ids.value, row.id];
}
</script>

<template>
  <div class="compare" data-testid="sc-app-comparison">
    <section class="care-card">
      <div class="care-actions">
        <h3 class="grow">Choose apps</h3>
        <span class="hint">{{ ids.length }} of {{ comparisonLimit }} selected</span>
      </div>
      <input
        v-model="query"
        class="input"
        type="search"
        autocomplete="off"
        placeholder="Find an app"
        aria-label="Find an app to compare"
      />
      <div class="care-actions">
        <select v-model="area" class="select grow" aria-label="Comparison scope">
          <option value="all">All scopes</option>
          <option value="account">This account</option>
          <option value="shared">Computer-wide</option>
        </select>
        <template v-if="applications.length > pageSize">
          <button type="button" class="icon-btn" aria-label="Previous apps" :disabled="page === 0" @click="page--">
            <AppIcon name="left" :size="18" />
          </button>
          <button
            type="button"
            class="icon-btn"
            aria-label="Next apps"
            :disabled="(page + 1) * pageSize >= applications.length"
            @click="page++"
          >
            <AppIcon name="chevron" :size="18" />
          </button>
        </template>
      </div>
      <p v-if="applications.length" class="hint" role="status">
        {{ page * pageSize + 1 }}–{{ page * pageSize + visible.length }} of {{ applications.length }} entries
      </p>
      <p v-else class="hint" role="status">No matches in the checked sources.</p>
      <div :key="page" class="picker scroll" role="group" aria-label="Choose apps for comparison">
        <label v-for="row in visible" :key="row.id" :class="{ picked: ids.includes(row.id) }" class="entry">
          <input
            type="checkbox"
            :checked="ids.includes(row.id)"
            :disabled="disabled || (!ids.includes(row.id) && ids.length >= comparisonLimit)"
            @change="toggle(row)"
          />
          <NativeAppIcon :token="row.entry.token" :name="row.entry.name" />
          <span>
            <bdi>{{ row.name }}</bdi>{{ row.entry.version ? ' · ' + row.entry.version : '' }}
            <span class="hint">{{ row.source.label }} · {{ scope(row.source) }}</span>
          </span>
        </label>
      </div>
      <p class="hint">Changing scope or refreshing clears the selection.</p>
    </section>
    <section class="care-card">
      <div class="care-actions">
        <h3 class="grow">Review together</h3>
        <button v-if="ids.length" type="button" class="btn quiet" @click="ids = []">
          <AppIcon name="close" :size="16" />Clear selection
        </button>
      </div>
      <div v-if="!comparison.selected.length" class="empty">
        <AppIcon name="compare" :size="36" />
        <p>Choose apps to compare versions, startup items, helpers and data folders.</p>
      </div>
      <template v-else>
        <div class="metrics" role="status">
          <div>
            <AppIcon name="apps" :size="19" /><span>{{ comparison.selected.length }}</span
            >Selected
          </div>
          <div>
            <AppIcon name="nodes" :size="19" /><span>{{ comparison.links.length }}</span
            >Name matches
          </div>
          <div :class="{ warn: comparison.shared > 0 }">
            <AppIcon name="layers" :size="19" /><span>{{ comparison.shared }}</span
            >Possibly shared
          </div>
        </div>
        <p v-if="comparison.shared || comparison.repeated" class="care-note">
          Keep shared items. {{ comparison.outside ? 'An app outside the selection also matches.' : '' }}
          {{ comparison.repeated ? 'Compare versions and accounts before choosing a copy.' : '' }}
        </p>
        <p v-if="comparison.computerWide" class="hint">
          {{ plural(comparison.computerWide, 'computer-wide entry', 'computer-wide entries') }} · Check with other users first.
        </p>
        <ul class="care-list selection">
          <li v-for="row in comparison.selected" :key="row.id">
            <NativeAppIcon :token="row.entry.token" :name="row.entry.name" :size="28" />
            <span class="grow"
              ><bdi>{{ row.name }}</bdi
              >{{ row.entry.version ? ' · ' + row.entry.version : '' }}
              <span class="hint">{{ row.source.label }} · {{ scope(row.source) }}</span>
            </span>
            <button
              type="button"
              class="btn quiet"
              :disabled="disabled"
              :aria-label="'Open details for ' + row.name + ', ' + row.source.label + ', ' + scope(row.source)"
              @click="emit('inspect', row.id)"
            >
              Details <AppIcon name="chevron" :size="14" />
            </button>
            <button
              class="icon-btn"
              type="button"
              :disabled="disabled"
              :aria-label="'Deselect ' + row.name + ', ' + row.source.label + ', ' + scope(row.source)"
              @click="toggle(row)"
            >
              <AppIcon name="close" :size="15" />
            </button>
          </li>
        </ul>
        <p class="hint">Open Details for individual uninstall options. Leaving this screen clears the selection.</p>
        <template v-if="comparison.links.length">
          <h3>Possible connections</h3>
          <ul class="care-list" data-testid="sc-shared-items">
            <li v-for="match in comparison.links.slice(0, shown)" :key="match.row.id">
              <AppIcon
                :name="match.row.source.kind === 'data' ? 'folder' : match.row.source.kind === 'startup' ? 'play' : 'layers'"
                :size="18"
              />
              <span class="grow"
                ><bdi>{{ match.row.name }}</bdi> · {{ evidence[match.row.source.kind] }}
                <span class="hint"
                  >{{ match.row.source.label }} · {{ scope(match.row.source)
                  }}{{ match.mixedScope ? ' · Different scope' : '' }}</span
                >
              </span>
              <span class="count" :class="{ warn: match.candidates > 1 }">{{ plural(match.candidates, 'possible app') }}</span>
            </li>
          </ul>
          <button v-if="comparison.links.length > shown" type="button" class="btn quiet" @click="shown += 6">
            Show more matches
          </button>
        </template>
        <p class="hint">Names alone can’t confirm ownership. Other helpers and folders may be missing.</p>
      </template>
      <p v-if="gaps" class="hint"><AppIcon name="warning" :size="15" />{{ plural(gaps, 'source') }} with gaps</p>
    </section>
  </div>
</template>

<style scoped>
.compare {
  display: grid;
  align-items: start;
  gap: 14px;
  grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
}
.picker {
  max-height: 392px;
  overflow: auto;
}
.entry {
  display: grid;
  grid-template-columns: auto auto minmax(0, 1fr);
  align-items: center;
  gap: 10px;
  padding: 10px 8px;
  cursor: pointer;
  border-radius: var(--r);
}
.entry:hover {
  background: var(--sunken);
}
.entry.picked {
  background: var(--tint);
  color: var(--tint-ink);
}
.entry,
li {
  font-size: 14px;
}
li .grow {
  min-width: 100px;
}
li .hint,
.entry .hint {
  display: block;
  margin-top: 3px;
}
.input,
.select {
  width: 100%;
  min-width: 0;
}
.select {
  width: auto;
}
.empty {
  display: grid;
  justify-items: center;
  gap: 14px;
  padding: 36px 12px;
  text-align: center;
  color: var(--muted);
}
.empty svg,
li svg {
  color: var(--action);
}
.metrics {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 7px;
}
.metrics div,
.count {
  background: var(--tint);
  color: var(--tint-ink);
  padding: 10px;
  border-radius: var(--r);
  font-size: 12px;
}
.metrics div {
  display: grid;
  gap: 5px;
  align-content: start;
}
.metrics span {
  font: 500 24px/1.1 var(--display);
}
.count {
  padding: 4px 8px;
}
.metrics .warn,
.count.warn {
  background: var(--warn-tint);
  color: var(--warn);
}
@container (max-width:750px) {
  .compare {
    grid-template-columns: minmax(0, 1fr);
  }
  .picker {
    max-height: 190px;
  }
}
</style>
