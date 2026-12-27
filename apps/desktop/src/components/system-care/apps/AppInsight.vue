<script setup lang="ts">
import { computed, ref } from 'vue';
import type { CareActivity } from '@/bindings/CareActivity';
import AppIcon from '@/components/AppIcon.vue';
import { bytes, plural } from '@/lib/format';
import { connections, observed, tip } from '@/lib/system-care/apps/insights';
import { evidence, scope, type Finding } from '@/lib/system-care/apps/inventory';
import { returnClues, startupAdvice } from '@/lib/system-care/apps/profile';
import { launchGuide } from '@/lib/system-care/apps/model';

const props = defineProps<{
  row: Finding;
  rows: Finding[];
  platform?: string;
  sample: CareActivity | null;
  pending: boolean;
  disabled: boolean;
  failed: boolean;
  area: 'overview' | 'files' | 'startup' | 'remove';
}>();
const emit = defineEmits<{ inspect: [id: number]; measure: [] }>();
const related = computed(() =>
  connections(props.row, props.rows).filter(({ other }) => {
    if (props.area === 'files') return other.source.kind === 'data';
    if (props.area === 'startup') return other.source.kind === 'startup' || other.source.kind === 'background';
    if (props.area === 'remove') return other.source.kind !== 'data';
    return true;
  }),
);
const reasons = computed(() => returnClues(props.row, props.rows));
const launch = computed(() => startupAdvice(props.row.source.label));
const registration = computed(
  () => props.row.current && (props.row.source.kind === 'startup' || props.row.source.kind === 'background'),
);
const others = computed(() => {
  if (props.area !== 'files' && props.area !== 'remove') return [];
  const matches = connections(props.row, props.rows);
  const candidates = new Map<number, Finding>();
  for (const { other } of matches.slice(0, 16)) {
    if (other.source.kind === 'app') candidates.set(other.id, other);
    else
      for (const { other: owner } of connections(other, props.rows)) {
        if (owner.id !== props.row.id && owner.source.kind === 'app') candidates.set(owner.id, owner);
      }
    if (candidates.size > 8) break;
  }
  return [...candidates.values()].slice(0, 8);
});
const matches = computed(() => observed(props.row, props.sample));
const trigger = ref(0);
const prompts = computed(() => launchGuide(props.platform).slice(0, 6));
const shown = ref(5);
</script>
<template>
  <div v-if="area === 'overview'" class="guidance">
    <AppIcon name="shield" :size="18" />
    <p>{{ tip(row, !!matches.length, platform) }}</p>
  </div>
  <section v-if="area === 'files' || area === 'remove'" class="detail">
    <div class="care-actions"><AppIcon name="shield" :size="17" />What stays protected</div>
    <p class="hint">
      QuireHut keeps documents, settings and shared files out of its cleanup. An installer may have its own choices.
    </p>
    <p class="hint">Supported caches get a separate review after removal is verified.</p>
    <div v-if="others.length" class="care-note">
      <p>These entries might share files or helpers. Keep those items in place.</p>
      <p v-for="other in others" :key="other.id">
        <bdi>{{ other.name }}</bdi> · {{ other.entry.version || other.source.label }} · {{ scope(other.source) }}
      </p>
    </div>
    <p v-if="area === 'files' && !related.length" class="hint">
      No matching folder name in the checked locations. Other data may still exist.
    </p>
  </section>
  <section v-if="area === 'startup' || registration" class="detail">
    <div class="care-actions">
      <AppIcon name="play" :size="16" />{{ registration ? 'What can start it?' : 'Why did it come back?' }}
    </div>
    <template v-if="registration">
      <p>{{ launch.why }}</p>
      <p class="hint">{{ launch.impact }}</p>
      <p v-if="row.entry.owner" class="hint">
        Inside <bdi>{{ row.entry.owner }}</bdi>
      </p>
      <p v-if="!row.entry.login" class="hint">Check whether this entry is on in your login settings.</p>
    </template>
    <p v-for="reason in reasons" :key="reason" class="hint">{{ reason }}</p>
  </section>
  <details v-if="area === 'overview' && row.current && row.source.kind !== 'data'">
    <summary><AppIcon name="scan" :size="16" /> Activity details</summary>
    <section class="detail">
      <div class="care-actions">
        <span class="grow">Activity</span>
        <button
          type="button"
          class="btn quiet"
          :disabled="disabled || pending"
          data-testid="sc-app-activity"
          @click="emit('measure')"
        >
          <AppIcon :name="sample ? 'retry' : 'scan'" :size="16" />{{
            pending ? 'Checking…' : sample ? 'Check again' : 'Check processes'
          }}
        </button>
      </div>
      <div role="status" data-testid="sc-app-activity-status">
        <p v-if="failed" class="hint">Couldn’t read activity. Try again.</p>
        <template v-else-if="sample">
          <p class="hint">
            {{ new Date(sample.observedAt).toLocaleTimeString() }} · {{ sample.partial ? 'Partial sample' : 'Process sample' }}
          </p>
          <template v-if="matches.length">
            <div v-for="(match, index) in matches" :key="index" class="sample">
              <span class="grow"
                ><bdi>{{ match.name }}</bdi> · {{ plural(match.instances, 'process', 'processes') }}</span
              >
              <span>{{
                match.cpuPercent == null
                  ? 'CPU unknown'
                  : match.cpuPercent.toLocaleString(undefined, { maximumFractionDigits: 1 }) + '% CPU'
              }}</span>
              <span>{{ match.memoryBytes == null ? 'Memory unknown' : bytes(match.memoryBytes) + ' memory' }}</span>
              <span v-if="match.cpuPercent !== null" class="rail" aria-hidden="true"
                ><span :style="{ width: Math.min(100, Math.max(0, match.cpuPercent)) + '%' }"
              /></span>
            </div>
            <p class="hint">Same name only. The owner and reason for starting are unknown.</p>
          </template>
          <p v-else class="hint">No matching name in this sample. The app could still be running.</p>
        </template>
        <p class="hint" v-else-if="!pending">Compare process names on this computer.</p>
      </div>
    </section>
  </details>
  <details v-if="related.length">
    <summary><AppIcon name="nodes" :size="16" /> Related entries</summary>
    <section class="detail" data-testid="sc-app-connections">
      <div class="care-actions">
        <AppIcon name="nodes" :size="17" />
        <span>{{ plural(related.length, 'possible connection') }}</span>
      </div>
      <p class="hint">Similar names don’t establish ownership.</p>
      <button
        v-for="{ other, reason } in related.slice(0, shown)"
        :key="other.id"
        type="button"
        class="relation"
        :disabled="disabled"
        @click="emit('inspect', other.id)"
      >
        <AppIcon
          :name="({ app: 'apps', startup: 'play', data: 'folder', background: 'layers' } as const)[other.source.kind]"
          :size="18"
        />
        <span>
          <bdi>{{ other.name }}</bdi>{{ other.entry.version ? ' · ' + other.entry.version : '' }}
          <span class="hint"
            >{{ evidence[other.source.kind] }} · {{ other.source.label }} · {{ scope(other.source) }} · {{ reason }}</span
          >
        </span>
        <AppIcon name="chevron" :size="15" />
      </button>
      <button v-if="related.length > shown" type="button" class="btn quiet" @click="shown += 5">Show more matches</button>
    </section>
  </details>
  <details v-if="(area === 'startup' || registration) && row.current" class="detail">
    <summary><AppIcon name="play" :size="16" />Why did it open?</summary>
    <select v-model="trigger" class="select" aria-label="When did this app appear?">
      <option v-for="(item, index) in prompts" :key="item.label" :value="index">{{ item.label }}</option>
    </select>
    <p role="status" class="hint">{{ prompts[trigger]?.advice }}</p>
  </details>
</template>
<style scoped>
.guidance,
.detail {
  padding: 10px 12px;
  border-radius: var(--r);
  background: var(--panel);
}
.guidance {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  font-size: 13px;
  color: var(--tint-ink);
  background: var(--tint);
}
.guidance svg {
  flex: none;
}
.detail {
  min-width: 0;
  font-size: 14px;
}
.detail + .detail {
  margin-top: 1px;
}
.detail > .hint,
.detail .select,
.sample {
  margin-block: 6px;
}
.sample {
  font-variant-numeric: tabular-nums;
  display: flex;
  align-items: center;
  gap: 6px 12px;
  flex-wrap: wrap;
  padding-block: 6px;
}
.rail {
  width: 100%;
  height: 5px;
  background: var(--sunken);
  border-radius: 4px;
  overflow: hidden;
}
.rail span {
  display: block;
  height: 100%;
  background: var(--action);
}
.relation {
  display: grid;
  width: 100%;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  text-align: left;
  gap: 10px;
  padding: 9px 6px;
  border-radius: var(--r);
  overflow-wrap: anywhere;
}
.relation svg,
summary {
  color: var(--action);
}
summary {
  cursor: pointer;
}
.relation:hover {
  background: var(--tint);
}
.relation .hint {
  display: block;
}
.select {
  width: 100%;
  min-width: 0;
}
</style>
