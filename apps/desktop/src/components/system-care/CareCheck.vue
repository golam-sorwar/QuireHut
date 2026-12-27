<script setup lang="ts">
import { computed, ref, watch, nextTick } from 'vue';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import { useCareRun } from '@/lib/system-care/careRun';
import { groups, keyFor, protectedSource, total, type Card, type CacheKind } from '@/lib/system-care/check';
import { saveSettings, savingSettings, settings } from '@/lib/store';
import { bytes, exact, plural } from '@/lib/format';
import AppIcon from '@/components/AppIcon.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import QuireSheets from './QuireSheets.vue';
import CheckReview from './CheckReview.vue';
import CarePreferences from './CarePreferences.vue';
const props = defineProps<{ context: SystemCareContext; enabled: boolean }>();
const emit = defineEmits<{ request: [event: SystemCareRequest]; active: [show: boolean]; recovery: []; guide: []; quick: [] }>();
const {
  stage,
  progress,
  checked,
  data,
  keys,
  confirmed,
  cards,
  summary,
  rows,
  selection,
  amount,
  finished,
  parts,
  pending,
  held,
  message,
  leave,
  review,
  start,
  apply,
  finish,
} = useCareRun(
  () => props.context,
  (e) => emit('request', e),
);
const title = ref<HTMLElement>();
const mode = ref<CacheKind>('cleanup');
const prefs = ref<'history' | 'ignore'>();
const word = ref('');
const discard = ref<number>();
const batch = computed(() => (discard.value === undefined ? undefined : parts.value[discard.value]));
const changing = computed(() => props.context.busy || !props.context.visible || !!savingSettings.value || pending.value);
const result = computed(() => parts.value.flatMap((p) => p.moved));
const count = (n: number | null) => (n === null ? 'Size unknown' : bytes(n));
const when = computed(() => new Date(checked.value).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' }));
const working = computed(() => stage.value === 'checking');
watch(stage, async (next) => {
  emit('active', next !== 'welcome');
  await nextTick();
  if (!props.context.visible || next === 'checking' || next === 'moving') return;
  title.value?.focus({ preventScroll: true });
  const panel = title.value?.closest('[role=tabpanel]');
  if (panel) panel.scrollTop = 0;
});
watch(
  () => props.context.visible,
  (shown) => {
    if (!shown) {
      prefs.value = undefined;
      close();
    }
  },
);
function gap(id: Card['id']) {
  const d = data.value;
  switch (id) {
    case 'apps':
      return 'Some app or startup locations were skipped.';
    case 'storage':
      return 'Free space on the temporary drive is unknown.';
    case 'maintenance':
      return 'A workspace or warning reading is missing.';
    case 'performance':
      return d.performance ? 'Some running apps could not be measured.' : 'CPU readings were unavailable.';
    case 'cleanup':
      if (held.value === null) return 'Recovery could not be fully read.';
  }
  const plan = d[id];
  if (!plan) return 'No cache reading is available.';
  if (plan.limited) return 'Only part of these folders was checked.';
  const first = plan.sources.find((s) => !['Missing', 'Checked'].includes(s.status));
  return first ? first.name + ' · ' + first.status : 'Recent list setting unavailable.';
}
function open(card: Card) {
  if (working.value) return;
  if (card.id === 'cleanup' || card.id === 'privacy') {
    mode.value = card.id;
    stage.value = 'review';
    return;
  }
  if (card.id === 'apps') emit('request', { type: 'inventory', kind: 'startup' });
  else
    emit('request', {
      type: 'navigate',
      section: card.id,
      task: card.id === 'performance' ? 'processes' : card.id === 'maintenance' ? 'ready' : 'large',
    });
}
function close() {
  word.value = '';
  discard.value = undefined;
}
function remove() {
  if (discard.value === undefined || word.value !== 'DELETE') return;
  void finish(discard.value, 'discard', word.value);
  close();
}
async function ignore(source: string) {
  const key = keyFor(source);
  if (savingSettings.value || settings.careIgnored.includes(key)) return;
  await saveSettings({ careIgnored: [...settings.careIgnored, key] });
  if (!settings.careIgnored.includes(key)) message.value = 'Could not save this exception.';
}
function openRecovery() {
  leave();
  emit('recovery');
}
</script>

<template>
  <div v-if="stage === 'welcome' || working" class="welcome overview" data-testid="sc-care-welcome">
    <div class="intro">
      <div class="eyebrow"><AppIcon name="scan" :size="19" /> Care Check</div>
      <h2 tabindex="-1" ref="title">{{ working ? 'Checking your computer' : 'How’s your computer?' }}</h2>
      <p role="status">{{ working ? finished.length + ' of 6 checks finished' : 'Six checks. You choose what changes.' }}</p>
      <div class="care-actions">
        <button v-if="working" type="button" class="btn" data-testid="sc-stop-check" @click="leave('stopped')">
          Cancel check
        </button>
        <template v-else>
          <button type="button" class="btn primary" data-testid="sc-start-check" :disabled="!enabled" @click="start">
            <AppIcon name="scan" :size="19" />Check this computer
          </button>
          <button type="button" class="btn" data-testid="sc-guide" :disabled="!enabled" @click="emit('guide')">
            <AppIcon name="checklist" :size="17" />Guide me
          </button>
        </template>
      </div>
    </div>
    <QuireSheets :working="working" :completed="finished" />
    <div class="links" v-if="!working">
      <button type="button" @click="prefs = 'history'" data-testid="sc-check-history">
        <AppIcon name="history" :size="16" />History
      </button>
      <button type="button" @click="prefs = 'ignore'" data-testid="sc-check-ignored">
        <AppIcon name="shield" :size="16" />Ignore list
      </button>
      <button type="button" data-testid="sc-quick" :disabled="!enabled" @click="emit('quick')">
        <AppIcon name="layers" :size="16" />Quick scan
      </button>
    </div>
  </div>
  <div v-if="stage === 'results'" class="care-actions report" data-testid="sc-results">
    <div class="grow">
      <h2 ref="title" tabindex="-1">{{ summary.title }}</h2>
      <span class="hint"
        >{{ when }} ·
        {{
          summary.count
            ? plural(summary.count, 'area') + ' worth reviewing'
            : summary.partial
              ? 'Some readings were unavailable.'
              : 'Nothing needs attention.'
        }}</span
      >
    </div>
    <details v-if="summary.partial" class="partial">
      <summary>{{ summary.title === 'Not fully checked' ? 'See coverage' : 'Not fully checked' }}</summary>
      <p v-for="card in cards.filter((c) => c.partial)" :key="card.id">
        {{ card.title }} ·
        {{ gap(card.id) }}
      </p>
    </details>
    <button type="button" class="btn" @click="start"><AppIcon name="retry" :size="16" />Check again</button>
    <button type="button" class="btn" @click="leave()">Done</button>
  </div>
  <div v-if="stage === 'results' || working" class="cards">
    <article
      v-for="card in cards"
      :key="card.id"
      :data-section="card.id"
      class="care-card result"
      :class="{ keyed: card.state !== 'quiet', waiting: !finished.includes(card.id) }"
    >
      <h3>
        <span class="symbol"><AppIcon :name="card.icon" :size="21" /></span>{{ card.title }}
      </h3>
      <template v-if="finished.includes(card.id)">
        <strong class="metric">{{ card.value }}</strong>
        <p class="hint">{{ card.detail }}</p>
        <div class="safe"><AppIcon :name="groups[card.safety]" :size="16" />{{ card.safety }}</div>
        <button type="button" class="btn" :disabled="working" :data-testid="'sc-check-' + card.id" @click="open(card)">
          {{ card.button }}<AppIcon name="chevron" :size="15" />
        </button>
      </template>
      <span v-else>Checking…</span>
    </article>
  </div>
  <div v-if="stage === 'results'" class="care-actions links-row">
    <button class="btn" type="button" @click="openRecovery">
      <AppIcon name="history" :size="16" />Recovery · {{ count(held) }}
    </button>
    <span class="hint" v-if="held">Review held files first if you need space.</span>
    <span class="grow"></span>
    <button class="btn quiet" type="button" @click="prefs = 'ignore'">Ignore list</button>
    <button class="btn quiet" type="button" @click="prefs = 'history'">History</button>
  </div>
  <template v-if="stage === 'review'">
    <div class="care-actions">
      <button type="button" class="btn" @click="stage = 'results'">‹ Results</button>
      <h2 ref="title" tabindex="-1" class="grow">{{ mode === 'privacy' ? 'Browser caches' : 'Cache review' }}</h2>
      <button type="button" class="btn" @click="mode = mode === 'privacy' ? 'cleanup' : 'privacy'">
        {{ mode === 'privacy' ? 'Other caches' : 'Browser caches' }}
      </button>
      <button
        v-if="mode === 'privacy'"
        type="button"
        class="btn"
        @click="emit('request', { type: 'navigate', section: 'privacy' })"
      >
        More privacy tools
      </button>
    </div>
    <CheckReview :key="mode" :mode="mode" :rows="rows" :plan="data[mode] ?? null" v-model="keys" @ignore="ignore" />
  </template>
  <div v-if="stage === 'review' || stage === 'results'" class="bar care-actions">
    <div class="grow">
      <h3>{{ selection.length }} selected · {{ bytes(amount) }}</h3>
      <p class="hint">
        Moving frees 0 B.
        {{
          amount
            ? 'Deletion later may free less than ' + bytes(amount) + ' if data is shared.'
            : 'Review files to choose what moves.'
        }}
      </p>
    </div>
    <button type="button" class="btn quiet" :disabled="!selection.length" @click="keys = []">Clear</button>
    <button
      type="button"
      class="btn primary"
      :disabled="!selection.length || changing"
      data-testid="sc-review-plan"
      @click="review"
    >
      Review plan
    </button>
  </div>
  <div v-if="stage === 'confirm' || stage === 'moving'" class="care-card">
    <h2 ref="title" tabindex="-1">{{ stage === 'moving' ? 'Moving to Recovery…' : 'Review plan' }}</h2>
    <h3>{{ plural(selection.length, 'item') }} · {{ bytes(amount) }}</h3>
    <p>These files will stay on this drive. You can restore them from Recovery. Other files and sign-ins stay in place.</p>
    <ul class="care-list scroll chosen" aria-label="Files in this plan" tabindex="0">
      <li v-for="row in selection" :key="row.item.id" :class="{ completed: progress.get(row.item.id) === 'moved' }">
        <AppIcon name="layers" :size="18" /><bdi class="grow">{{ row.item.source }} · {{ row.item.name }}</bdi
        >{{ stage === 'moving' ? (progress.get(row.item.id) ?? 'Waiting') : exact(row.item.bytes) }}
      </li>
    </ul>
    <p class="hint">Apps may need to download these again. Nothing is permanently deleted.</p>
    <template v-if="stage === 'confirm'">
      <label class="row"
        ><input type="checkbox" v-model="confirmed" data-testid="sc-check-closed" />I’ve closed the apps and browsers using these
        files.</label
      >
      <div class="care-actions">
        <button type="button" class="btn" @click="stage = 'results'">Back to results</button>
        <button type="button" class="btn primary" :disabled="changing || !confirmed" data-testid="sc-check-apply" @click="apply">
          Move to Recovery
        </button>
      </div>
    </template>
    <progress v-else :value="progress.size" :max="selection.length" aria-label="Completed items" />
  </div>
  <div v-if="stage === 'stopped' || stage === 'expired'" class="care-card state" role="status">
    <AppIcon name="history" :size="36" />
    <h2 ref="title" tabindex="-1">{{ stage === 'expired' ? 'Check again before making changes' : 'Check cancelled' }}</h2>
    <p>{{ stage === 'expired' ? 'The review is out of date.' : 'No files changed.' }}</p>
    <div class="care-actions">
      <button class="btn primary" type="button" @click="start">Check again</button
      ><button type="button" class="btn" @click="leave()">Done</button>
    </div>
  </div>
  <template v-if="stage === 'finished'">
    <div class="care-card receipt">
      <svg viewBox="0 0 52 50" width="48" height="48" aria-hidden="true">
        <path
          d="M3 24 26 3 49 24V46H33V28H19V46H3Z"
          fill="none"
          stroke="currentColor"
          stroke-width="3"
          stroke-linejoin="round"
          pathLength="1"
        />
      </svg>
      <div class="grow">
        <h2 tabindex="-1" ref="title" data-testid="sc-check-finished">
          {{ result.length ? bytes(total(result)) + ' in Recovery' : 'Check complete' }}
        </h2>
        <p>{{ result.length ? 'Moving freed 0 B. Undo the move or review permanent deletion.' : 'Review each result below.' }}</p>
      </div>
      <button class="btn" type="button" :disabled="changing" @click="openRecovery">Open Recovery</button>
      <button class="btn" type="button" :disabled="changing" @click="leave()">Done</button>
    </div>
    <article v-for="(part, i) in parts" :key="part.kind" class="care-card" data-testid="sc-check-outcome">
      <h3>{{ part.kind === 'privacy' ? 'Browser caches' : 'System Cleanup' }}</h3>
      <p role="status">
        {{ part.moved.length }} held · {{ part.restored.length }} restored · {{ part.discarded.length }} deleted ·
        {{ part.skipped.length }} skipped · {{ part.failed.length }} unverified
      </p>
      <p v-if="part.failed.length || part.skipped.length" class="care-note">
        A file may have changed, moved or been in use. Check Recovery before trying again.
      </p>
      <p v-if="part.discarded.length && part.report?.availableChange != null" class="care-value">
        {{
          part.report.availableChange === 0
            ? 'Free space unchanged'
            : bytes(Math.abs(part.report.availableChange)) + (part.report.availableChange > 0 ? ' more free' : ' less free')
        }}
      </p>
      <p v-if="part.discarded.length" class="care-note">
        {{
          part.report?.availableBefore != null && part.report.availableAfter != null
            ? 'Free space changed from ' +
              bytes(part.report.availableBefore) +
              ' to ' +
              bytes(part.report.availableAfter) +
              '. Other work may affect this reading.'
            : 'Change in free space unavailable.'
        }}
      </p>
      <details>
        <summary>See details</summary>
        <ul class="care-list">
          <li v-for="item in part.items" :key="item.id">
            <span class="grow">{{ item.source }} · {{ item.name }}</span
            >{{ bytes(item.bytes) }} ·
            {{
              part.moved.includes(item)
                ? 'Moved'
                : part.restored.includes(item)
                  ? 'Restored'
                  : part.discarded.includes(item)
                    ? 'Deleted'
                    : part.skipped.includes(item)
                      ? 'Skipped'
                      : 'Unverified'
            }}
          </li>
        </ul>
      </details>
      <div v-if="part.moved.length" class="care-actions">
        <button
          type="button"
          class="btn primary"
          :disabled="changing"
          data-testid="sc-check-undo"
          @click="finish(i, 'restore', '')"
        >
          <AppIcon name="undo" :size="17" />Undo move
        </button>
        <button
          type="button"
          class="btn"
          :disabled="changing || part.moved.some((item) => protectedSource(item.source, settings.careIgnored))"
          data-testid="sc-check-delete"
          @click="discard = i"
        >
          Review deletion · {{ bytes(total(part.moved)) }}
        </button>
      </div>
    </article>
  </template>
  <p v-if="message" role="alert" class="care-note">{{ message }}</p>
  <ModalDialog v-if="batch" title="Permanently delete these files?" @close="close">
    <p>
      {{ plural(batch.moved.length, 'item') }} · {{ exact(total(batch.moved)) }}. You cannot undo this. Apps may need to download
      these again.
    </p>
    <ul class="care-list scroll chosen" tabindex="0">
      <li v-for="item in batch.moved" :key="item.id">{{ item.source }} · {{ item.name }} · {{ bytes(item.bytes) }}</li>
    </ul>
    <label>Type DELETE to confirm <input v-model="word" class="input" autocomplete="off" /></label>
    <div class="care-actions">
      <button type="button" class="btn" @click="close">Cancel</button
      ><button type="button" class="btn danger" :disabled="word !== 'DELETE' || changing" @click="remove">
        Delete permanently
      </button>
    </div>
  </ModalDialog>
  <CarePreferences v-if="prefs" :page="prefs" @close="prefs = undefined" />
</template>
<style scoped>
.welcome {
  position: relative;
  display: grid;
  grid-template-columns: 1fr minmax(210px, 32%);
  gap: 10px;
  align-items: center;
  color: white;
  background: radial-gradient(ellipse at 74% 128%, #21825b, transparent 58%), linear-gradient(115deg, #0d5c36, #083a28);
  border-radius: var(--r-l);
  padding: 16px clamp(22px, 3cqw, 42px);
  box-shadow: var(--shadow-1);
  overflow: hidden;
}
.welcome::before {
  content: '';
  position: absolute;
  inset: 0;
  pointer-events: none;
  background: repeating-radial-gradient(
    ellipse 290px 210px at 89% 102%,
    transparent 0 16px,
    rgb(185 255 214 / 0.1) 17px,
    transparent 18px
  );
  mask-image: linear-gradient(to right, transparent 35%, black 100%);
}
.intro,
.links,
.sheets {
  position: relative;
}
.intro {
  padding-block: 8px;
}
.eyebrow,
.links,
.links button,
.safe,
.result h3 {
  display: flex;
  align-items: center;
  gap: 7px;
}
.eyebrow {
  font-size: 13px;
  color: #b1f5ce;
}
.welcome h2,
.report h2,
.receipt h2 {
  font: 500 clamp(25px, 3.2cqw, 40px)/1.16 var(--display);
  letter-spacing: -0.04em;
}
.welcome h2 {
  margin: 8px 0;
}
.welcome p,
.links {
  font-size: 14px;
  color: #e3f7ec;
}
.welcome .care-actions {
  margin-top: 19px;
}
.welcome .btn {
  min-height: 39px;
  background: #ffffff0b;
  border-color: #ffffff73;
  color: white;
  padding-inline: 16px;
}
.welcome .btn.primary {
  background: #4ed98a;
  color: #083a28;
  border-color: transparent;
}
.welcome .btn:hover {
  border-color: white;
}
.welcome .btn.primary:hover {
  background: #78ecac;
}
.welcome button:focus-visible {
  outline-color: white;
}
.links {
  position: absolute;
  top: 10px;
  right: 15px;
  flex-wrap: wrap;
  font-size: 13px;
}
.links button {
  color: inherit;
  border-radius: var(--r);
  padding: 6px;
  cursor: pointer;
}
.links button:hover {
  background: #ffffff20;
}
.sheets {
  margin-top: 14px;
  max-height: clamp(170px, 18cqw, 206px);
}
.cards {
  display: grid;
  gap: 12px;
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
.result {
  display: flex;
  flex-direction: column;
  align-items: start;
  gap: 7px;
  animation: open-card 0.22s ease-out;
  --signal: #4ed98a;
}
.result[data-section='apps'] {
  --signal: #8cc4ff;
}
.result[data-section='performance'] {
  --signal: #ffc45c;
}
.result[data-section='storage'] {
  --signal: #6fe0e6;
}
.result[data-section='privacy'] {
  --signal: #c9b6ff;
}
.result[data-section='maintenance'] {
  --signal: #cfe07a;
}
.result.keyed {
  background: linear-gradient(120deg, color-mix(in srgb, var(--signal) 12%, var(--panel)), var(--panel) 95%);
  border-color: color-mix(in srgb, var(--signal) 45%, var(--line));
}
.result h3,
.bar h3 {
  font-size: 15px;
}
.result .metric {
  font: 500 17px/1.26 var(--display);
  font-variant-numeric: tabular-nums;
}
.keyed .metric {
  font-size: 21px;
}
.result .btn {
  min-height: 29px;
  font-size: 13px;
}
.result p {
  flex: 1;
}
.result.waiting {
  opacity: 0.82;
}
.symbol {
  display: grid;
  place-items: center;
  min-width: 30px;
  height: 30px;
  border-radius: 9px;
  color: #10271e;
  background: var(--signal);
}
.safe {
  font-size: 12px;
  color: var(--muted);
}
.care-card.receipt {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
}
.receipt svg {
  color: var(--action);
  stroke-dasharray: 1;
  animation: draw 0.55s ease-out;
}
@keyframes open-card {
  from {
    opacity: 0.4;
    transform: translateY(7px);
  }
}
@keyframes draw {
  from {
    stroke-dashoffset: 1;
  }
}
.bar {
  position: sticky;
  bottom: 0;
  background: var(--panel);
  box-shadow: var(--shadow-1);
  padding: 12px 16px;
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  z-index: 1;
}
.chosen .completed {
  opacity: 0.6;
  transition: opacity 0.15s ease;
}
h2[tabindex='-1']:focus-visible {
  outline-offset: 3px;
  width: fit-content;
  border-radius: 4px;
  outline: 2px solid currentColor;
}
.chosen {
  max-height: 33vh;
  overflow: auto;
}
.state {
  justify-items: center;
  padding: 35px;
}
.partial {
  max-width: min(360px, 100%);
  font-size: 13px;
}
summary {
  cursor: pointer;
  color: var(--action);
}
:global([data-theme='contrast'] .system-care .welcome) {
  color: var(--ink);
  background: var(--panel);
  border: 1px solid var(--line);
}
:global([data-theme='contrast'] .system-care .welcome :is(p, .eyebrow, .links, .btn:not(.primary))) {
  color: var(--ink);
  border-color: var(--line);
}
@media (forced-colors: active) {
  .symbol,
  .welcome,
  .bar {
    border: 1px solid ButtonText;
  }
}
@container (max-width:890px) {
  .cards {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .links {
    position: relative;
    inset: auto;
    grid-column: 1/-1;
  }
  .sheets {
    margin: 0;
  }
}
@container (max-width:650px) {
  .welcome {
    grid-template-columns: minmax(0, 1fr);
  }
  .sheets {
    max-height: 116px;
    grid-row: 1;
  }
  .cards {
    grid-template-columns: minmax(0, 1fr);
  }
}
@media (min-height: 900px) {
  @container (min-width:1500px) {
    .welcome {
      padding-block: 32px;
    }
    .welcome h2 {
      font-size: 48px;
    }
    .welcome p {
      font-size: 16px;
    }
    .links {
      top: 16px;
      right: 22px;
    }
    .sheets {
      max-height: 270px;
    }
  }
}
@media (max-height: 740px) {
  @container (min-width:890px) {
    .welcome {
      padding: 10px 24px;
    }
    .welcome .intro {
      padding-block: 3px;
    }
    .welcome h2 {
      margin-block: 5px;
      font-size: 28px;
    }
    .welcome .care-actions {
      margin-top: 12px;
    }
    .welcome .sheets {
      max-height: 133px;
      margin-top: 12px;
    }
    .welcome .links {
      right: 12px;
      top: 2px;
    }
    .welcome .links button {
      font-size: 12px;
      padding: 4px;
    }
    .report h2 {
      font-size: 23px;
    }
    .cards {
      gap: 9px;
    }
    .care-card.result {
      display: grid;
      grid-template-columns: minmax(0, 1fr) auto;
      align-content: space-between;
      align-items: center;
      padding: 11px 13px;
      gap: 4px 6px;
    }
    .result h3,
    .result p,
    .result .metric {
      grid-column: span 2;
    }
    .result h3 {
      font-size: 14px;
    }
    .result .metric {
      font-size: 18px;
    }
    .result .hint {
      font-size: 12px;
    }
    .result .btn {
      grid-column: 2;
      padding-inline: 7px;
      min-height: 28px;
      font-size: 12px;
    }
    .safe {
      font-size: 11.5px;
      gap: 3px;
    }
    .symbol {
      height: 25px;
      min-width: 25px;
    }
    .bar {
      padding: 6px 12px;
    }
    .links-row .btn {
      min-height: 28px;
      font-size: 13px;
    }
  }
  .bar {
    position: static;
  }
}
</style>
