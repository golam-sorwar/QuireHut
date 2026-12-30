<script setup lang="ts">
/** Redesigned Text & Utilities workspace for Regex, UUID v4/v7, Timestamp (with TZ/DST/batch) and Cron builder. */
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import ModeBar from './ModeBar.vue';
import { UTILITY_MODES, type TextUtilitiesMode } from '@/lib/devtools/navigation';
import {
  COMMON_TIMEZONES,
  INTEGER_BASES,
  builderStateToCron,
  computeCronNextRuns,
  convertInteger,
  convertTimestamp,
  convertTimestampBatch,
  cronReference,
  cronToBuilderState,
  formatUuidList,
  generateUuidBatch,
  validateUuidBits,
  type CronBuilderState,
  type IntegerBase,
  type TimestampInputKind,
  type UuidVersion,
} from '@/lib/devtools/utilities';
import { copyToClipboard, invokeDevTool } from '@/lib/devtools';
import { REGEX_TEXT_LIMIT, explainRegex, lookRegex, regexAssertions, type RegexResult } from '@/lib/regex';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { useVisible } from '@/lib/shortcuts';

const props = defineProps<{
  activeMode: 'regex' | 'uuid' | 'timestamp' | 'cron';
}>();

const emit = defineEmits<{
  selectMode: [mode: TextUtilitiesMode];
  dirty: [value: boolean];
}>();

const modeBar = ref<{ closeOverlays: () => boolean }>();
const visible = useVisible();
const status = ref('');
const saving = ref(false);
const settings = ref(false);
const split = ref(48);
const panesEl = ref<HTMLElement>();
const basesOpen = ref(false);
const activeMode = computed(() => (basesOpen.value ? 'bases' : props.activeMode));
const integer = ref('');
const base = ref<IntegerBase>(10);
const converted = computed(() => (integer.value ? convertInteger(integer.value, base.value) : null));
watch(
  () => props.activeMode,
  () => {
    basesOpen.value = false;
  },
);
function selectMode(mode: TextUtilitiesMode | 'bases') {
  status.value = '';
  basesOpen.value = mode === 'bases';
  if (mode !== 'bases') emit('selectMode', mode);
}

/* ─────────────────────────── Regex state ─────────────────────────── */
const regexPattern = ref('');
const regexFlags = ref('g');
const regexText = ref('');
const regexReplace = ref('');
const regexResult = ref<RegexResult | null>(null);
const expectedCount = ref('');
const expectedFirst = ref('');
const assertions = computed(() =>
  regexResult.value ? regexAssertions(regexResult.value, expectedCount.value, expectedFirst.value) : '',
);
const regexSearching = ref(false);
const selectedMatch = ref(0);
let stopRegex = () => {};

watch(
  [regexPattern, regexText, regexFlags, regexReplace],
  () => {
    stopRegex();
    regexResult.value = null;
    selectedMatch.value = 0;
    regexSearching.value = Boolean(regexPattern.value);
    if (!regexPattern.value) return;
    const job = lookRegex(regexPattern.value, regexText.value, regexFlags.value, 2000, regexReplace.value);
    stopRegex = job.stop;
    void job.answer.then((found) => {
      if (stopRegex !== job.stop || !regexPattern.value) return;
      regexResult.value = found;
      regexSearching.value = false;
    });
  },
  { flush: 'sync' },
);

const regexSegments = computed(() => {
  const res = regexResult.value;
  const text = regexText.value;
  if (!res || !res.ok || !res.matches.length || text.length > 20_000) return [];
  const segs: { text: string; hit: boolean; active: boolean }[] = [];
  let pos = 0;
  for (let i = 0; i < res.matches.length; i += 1) {
    const m = res.matches[i]!;
    if (m.index < pos) continue;
    if (m.index > pos) segs.push({ text: text.slice(pos, m.index), hit: false, active: false });
    const end = m.index + m.match.length;
    segs.push({ text: m.match, hit: true, active: i === selectedMatch.value });
    pos = end;
  }
  if (pos < text.length) segs.push({ text: text.slice(pos), hit: false, active: false });
  return segs;
});

const regexReplacePreview = computed(() => regexResult.value?.replacement);

function applyRegexReplace() {
  if (regexReplacePreview.value === undefined) return;
  regexText.value = regexReplacePreview.value;
  status.value = 'Applied replacement preview to test text.';
}

/* ─────────────────────────── UUID state ─────────────────────────── */
const uuidVersion = ref<UuidVersion>('v4');
const uuidCount = ref(5);
const uuidUppercase = ref(false);
const uuidHyphens = ref(true);
const uuidFormat = ref<'text' | 'csv' | 'json'>('text');
const uuidBatch = ref<string[]>([]);
const uuidError = ref('');

function createUuidBatch() {
  const res = generateUuidBatch(uuidVersion.value, Number(uuidCount.value));
  if (!res.ok) {
    uuidError.value = res.error;
    return;
  }
  uuidError.value = '';
  uuidBatch.value = res.ids;
  status.value = `Generated ${res.ids.length} UUID ${uuidVersion.value} identifier${res.ids.length === 1 ? '' : 's'}.`;
}

const uuidFormatted = computed(() =>
  formatUuidList(uuidBatch.value, {
    uppercase: uuidUppercase.value,
    hyphens: uuidHyphens.value,
    format: uuidFormat.value,
  }),
);

async function copySingleUuid(id: string) {
  const out = formatUuidList([id], { uppercase: uuidUppercase.value, hyphens: uuidHyphens.value, format: 'text' });
  const res = await copyToClipboard(out, true);
  status.value = res.ok ? 'Copied identifier.' : (res.reason ?? 'Could not copy.');
}

/* ─────────────────────────── Timestamp state ─────────────────────────── */
const tsInput = ref('1735689600');
const tsUnit = ref<TimestampInputKind>('auto');
const previousTime = ref<{ input: string; unit: TimestampInputKind; batch: boolean }>();
function inspectSeconds(seconds: string) {
  basesOpen.value = false;
  previousTime.value ??= { input: tsInput.value, unit: tsUnit.value, batch: tsBatchMode.value };
  tsInput.value = seconds;
  tsUnit.value = 'seconds';
  tsBatchMode.value = false;
  status.value = 'Opened a timestamp in seconds.';
}
function restoreTime() {
  const previous = previousTime.value;
  if (!previous) return;
  tsInput.value = previous.input;
  tsUnit.value = previous.unit;
  tsBatchMode.value = previous.batch;
  previousTime.value = undefined;
  status.value = 'Restored the previous time input.';
}
const tsZone = ref('UTC');
const tsBatchMode = ref(false);
const tsTicking = ref(false);
const tsNow = ref(Date.now());
let tickTimer: ReturnType<typeof setInterval> | null = null;

function syncTimer() {
  if (tickTimer) {
    clearInterval(tickTimer);
    tickTimer = null;
  }
  if (tsTicking.value && visible.value && activeMode.value === 'timestamp') {
    tsNow.value = Date.now();
    tickTimer = setInterval(() => {
      tsNow.value = Date.now();
    }, 1000);
  }
}

watch([tsTicking, visible, activeMode], syncTimer);
onBeforeUnmount(() => {
  stopRegex();
  if (tickTimer) clearInterval(tickTimer);
});

function setNow() {
  const now = Date.now();
  tsNow.value = now;
  tsUnit.value = 'seconds';
  tsInput.value = String(Math.floor(now / 1000));
}

const tsConverted = computed(() => (tsInput.value.trim() ? convertTimestamp(tsInput.value, tsUnit.value, tsZone.value) : null));
const tsBatchResult = computed(() =>
  tsBatchMode.value && tsInput.value.trim() ? convertTimestampBatch(tsInput.value, tsUnit.value, tsZone.value) : null,
);

/* ─────────────────────────── Cron state ─────────────────────────── */
const cronExpr = ref('');
const cronZone = ref('UTC');
const cronRef = ref('');
const cronCount = ref(5);
const cronBuilder = reactive<CronBuilderState>({
  minute: '0',
  hour: '9',
  dayOfMonth: '*',
  month: '*',
  dayOfWeek: '1-5',
});
const cronBuilderEditable = computed(() => cronToBuilderState(cronExpr.value) !== null);
// A missing or split field could turn six fields into five, or vice versa.
const invalidCronField = computed(
  () => cronBuilderEditable.value && Object.values(cronBuilder).some((field) => field !== undefined && !/^\S+$/.test(field)),
);

watch(
  cronExpr,
  (val) => {
    const parsed = cronToBuilderState(val);
    if (parsed) Object.assign(cronBuilder, parsed);
  },
  { immediate: true },
);

function applyBuilder() {
  if (!invalidCronField.value) cronExpr.value = builderStateToCron(cronBuilder);
}

const cronExamples = [
  { label: 'Weekdays 09:00', expr: '0 9 * * 1-5' },
  { label: 'Every 15 min', expr: '*/15 * * * *' },
  { label: 'Every 10 sec', expr: '*/10 * * * * *' },
  { label: 'Daily midnight', expr: '0 0 * * *' },
  { label: 'First of month', expr: '30 8 1 * *' },
];

const cronRuns = computed(() => {
  if (!cronExpr.value.trim()) return null;
  if (invalidCronField.value) return { ok: false, error: 'Enter one value without spaces in each cron field.' } as const;
  return computeCronNextRuns(cronExpr.value, cronReference(cronRef.value), cronZone.value, cronCount.value);
});

/* ─────────────────────────── Shared preview & actions ─────────────────────────── */
const dirty = computed(() =>
  Boolean(
    regexPattern.value ||
    regexText.value ||
    regexReplace.value ||
    expectedCount.value ||
    expectedFirst.value ||
    integer.value ||
    uuidBatch.value.length ||
    previousTime.value ||
    (tsInput.value && tsInput.value !== '1735689600') ||
    cronExpr.value ||
    cronRef.value,
  ),
);
watch(dirty, (val) => emit('dirty', val), { immediate: true });

const errorText = computed(() => {
  if (activeMode.value === 'bases') return converted.value && !converted.value.ok ? converted.value.error : '';
  if (props.activeMode === 'regex') return regexResult.value && !regexResult.value.ok ? (regexResult.value.error ?? '') : '';
  if (props.activeMode === 'uuid') return uuidError.value;
  if (props.activeMode === 'timestamp') {
    if (tsBatchMode.value) return '';
    return tsConverted.value && !tsConverted.value.ok ? tsConverted.value.error : '';
  }
  return cronRuns.value && !cronRuns.value.ok ? cronRuns.value.error : '';
});

const previewText = computed(() => {
  if (activeMode.value === 'bases') {
    const result = converted.value;
    return result?.ok ? INTEGER_BASES.map((item) => `${item.name}: ${result.values[item.base]}`).join('\n') : '';
  }
  if (props.activeMode === 'regex') {
    const res = regexResult.value;
    if (!res) return regexPattern.value ? '' : 'No matches.';
    if (!res.ok) return '';
    const lines = res.matches.map((m, idx) => {
      const named = Object.entries(m.named ?? {})
        .map(([key, value]) => `  ${key}=${value === undefined ? '(unmatched)' : JSON.stringify(value)}`)
        .join('');
      return `#${idx + 1} @${m.index}: ${m.match}${m.groups.length ? `  groups=[${m.groups.join(', ')}]` : ''}${named}`;
    });
    if (assertions.value) lines.unshift(assertions.value);
    if (!res.matches.length && !res.truncated) lines.push('No matches.');
    if (res.truncated) lines.push('... more matches are not listed');
    if (res.cut) lines.push(`Only the first ${REGEX_TEXT_LIMIT.toLocaleString('en-US')} characters were searched.`);
    if (regexReplace.value && (res.cut || res.truncated)) lines.unshift('Shorten the search to preview a replacement.');
    return lines.join('\n');
  }
  if (props.activeMode === 'uuid') return uuidFormatted.value;
  if (props.activeMode === 'timestamp') {
    if (!tsInput.value.trim()) return '';
    if (tsBatchMode.value && tsBatchResult.value) {
      return tsBatchResult.value.rows
        .map((r) => `Row ${r.row}: ${r.ok ? `${r.utcIso}  (${r.zoneFormatted})` : `Error — ${r.error}`}`)
        .join('\n');
    }
    const c = tsConverted.value;
    if (!c || !c.ok) return '';
    const lines = [
      `Read as: ${c.usedKind}`,
      `UTC: ${c.utcIso}`,
      `${tsZone.value}: ${c.zoneFormatted}`,
      `Local: ${c.localFormatted}`,
      `Seconds: ${c.unixSeconds}`,
      `Milliseconds: ${c.unixMilliseconds}`,
    ];
    if (c.candidates?.length) {
      lines.push(`Candidates: ${c.candidates.map((x) => `${x.offsetLabel} (${x.utcIso})`).join(', ')}`);
    }
    return lines.join('\n');
  }
  if (!cronExpr.value.trim()) return '';
  const r = cronRuns.value;
  if (!r || !r.ok) return '';
  const fields = cronExpr.value.trim().split(/\s+/);
  const seconds = fields.length === 6 ? `Second: ${fields.shift()} | ` : '';
  const header = `${seconds}Minute: ${fields[0]} | Hour: ${fields[1]} | Day of month: ${fields[2]} | Month: ${fields[3]} | Day of week: ${fields[4]}`;
  const runs = r.runs.map((run, i) => `${i + 1}. ${run.formatted} (${run.utcIso})`);
  return [header, r.note, '', `Next ${r.runs.length} occurrences (${cronZone.value}):`, ...runs].join('\n');
});

function loadExample() {
  if (activeMode.value === 'bases') {
    base.value = 10;
    integer.value = '340282366920938463463374607431768211455';
    status.value = 'Loaded a 128-bit integer.';
  } else if (props.activeMode === 'regex') {
    regexPattern.value = 'order-(?<id>\\d+)';
    regexFlags.value = 'g';
    regexText.value = 'order-42 paid\norder-73 pending\norder-108 shipped';
    status.value = 'Loaded example: sample order numbers.';
  } else if (props.activeMode === 'uuid') {
    uuidVersion.value = 'v4';
    uuidCount.value = 5;
    createUuidBatch();
  } else if (props.activeMode === 'timestamp') {
    tsBatchMode.value = false;
    tsUnit.value = 'seconds';
    tsZone.value = 'UTC';
    tsInput.value = '1735689600';
    status.value = 'Loaded example: 2025-01-01 00:00:00 UTC.';
  } else {
    cronExpr.value = '0 9 * * 1-5';
    cronZone.value = 'America/New_York';
    status.value = 'Loaded example: weekdays at 09:00.';
  }
}

function clear() {
  status.value = '';
  switch (activeMode.value) {
    case 'bases':
      integer.value = '';
      base.value = 10;
      break;
    case 'regex':
      regexPattern.value = '';
      regexText.value = '';
      regexReplace.value = '';
      expectedCount.value = '';
      expectedFirst.value = '';
      regexFlags.value = 'g';
      break;
    case 'uuid':
      uuidBatch.value = [];
      uuidError.value = '';
      break;
    case 'timestamp':
      tsInput.value = '';
      tsUnit.value = 'auto';
      tsTicking.value = false;
      break;
    case 'cron':
      cronExpr.value = '';
      cronRef.value = '';
      break;
  }
}

async function copyOutput() {
  if (!previewText.value) return;
  const res = await copyToClipboard(previewText.value, true);
  status.value = res.ok ? 'Copied output to clipboard.' : (res.reason ?? 'Could not copy.');
}

async function saveOutput() {
  const content = previewText.value;
  if (!content || saving.value) return;
  saving.value = true;
  try {
    const ext = activeMode.value === 'uuid' && uuidFormat.value !== 'text' ? uuidFormat.value : 'txt';
    const grant = await call('pickSave', { name: `utilities-${activeMode.value}.${ext}` });
    if (!grant) {
      status.value = 'Save cancelled.';
      return;
    }
    await invokeDevTool('devtools.save', { tool: 'utilities', content }, [], grant.grant);
    status.value = 'Saved output locally.';
  } catch (e) {
    status.value = explain(asError(e)).title;
  } finally {
    saving.value = false;
  }
}

function onDividerDrag(event: PointerEvent) {
  const el = panesEl.value;
  if (!el) return;
  const bounds = el.getBoundingClientRect();
  if (!bounds.width) return;
  split.value = Math.max(26, Math.min(74, ((event.clientX - bounds.left) / bounds.width) * 100));
}

function onKeydown(event: KeyboardEvent) {
  if (event.isComposing) return;
  if (event.key === 'Escape') {
    if (modeBar.value?.closeOverlays()) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (settings.value) {
      event.preventDefault();
      event.stopPropagation();
      settings.value = false;
    }
  } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
    event.preventDefault();
    void saveOutput();
  }
}

defineExpose({
  loadExample,
  clear,
  copyOutput,
  saveOutput,
  createUuidBatch,
  regexPattern,
  regexText,
  tsInput,
  inspectSeconds,
  cronExpr,
});
</script>

<template>
  <section class="dt-ws" aria-label="Dev Utilities" @keydown="onKeydown">
    <div class="dt-bar dt-head fit-560">
      <span class="dt-emblem"><AppIcon name="sliders" :size="20" /></span>
      <div class="dt-name">
        <h2 id="devtool-title">Dev Utilities</h2>
        <p>Regex, UUID v4/v7, timestamps, cron and number bases</p>
      </div>
      <button
        type="button"
        class="dt-btn"
        aria-label="Load example"
        title="Load example"
        data-testid="load-example-btn"
        @click="loadExample"
      >
        <AppIcon name="doc" :size="15" /><span class="bar-word">Load example</span>
      </button>
      <button type="button" class="dt-btn" aria-label="Clear" title="Clear" @click="clear">
        <AppIcon name="trash" :size="15" /><span class="bar-word">Clear</span>
      </button>
      <slot name="size" />
    </div>

    <div class="dt-deck">
      <ModeBar ref="modeBar" :modes="UTILITY_MODES" :active="activeMode" label="Text and utility modes" @select="selectMode" />

      <div class="dt-bar dt-actions">
        <template v-if="activeMode === 'regex'">
          <span class="dt-encoding-chip">Bounded worker · 2 s timeout</span>
          <span class="dt-encoding-chip">Max 512 pattern · 200 matches</span>
        </template>
        <template v-else-if="activeMode === 'uuid'">
          <div class="dt-seg" role="group" aria-label="UUID version">
            <button type="button" class="dt-btn" :aria-pressed="uuidVersion === 'v4'" @click="uuidVersion = 'v4'">v4</button>
            <button type="button" class="dt-btn" :aria-pressed="uuidVersion === 'v7'" @click="uuidVersion = 'v7'">v7</button>
          </div>
          <label class="dt-label">
            <span>Count</span>
            <input v-model.number="uuidCount" class="dt-input num-sm" type="number" min="1" max="500" aria-label="UUID count" />
          </label>
          <button type="button" class="dt-btn accent" data-testid="uuid-generate-btn" @click="createUuidBatch">Generate</button>
          <label class="dt-label"><input v-model="uuidUppercase" class="dt-check" type="checkbox" /><span>Uppercase</span></label>
          <label class="dt-label"><input v-model="uuidHyphens" class="dt-check" type="checkbox" /><span>Hyphens</span></label>
        </template>
        <template v-else-if="activeMode === 'timestamp'">
          <select id="u04-unit" v-model="tsUnit" class="dt-select" aria-label="Unit">
            <option value="auto">Automatic</option>
            <option value="seconds">Seconds</option>
            <option value="milliseconds">Milliseconds</option>
            <option value="iso">ISO 8601</option>
            <option value="local">Local date/time</option>
          </select>
          <select v-model="tsZone" class="dt-select" aria-label="Timezone" data-testid="ts-zone-select">
            <option v-for="z in COMMON_TIMEZONES" :key="z" :value="z">{{ z }}</option>
          </select>
          <button type="button" class="dt-btn" @click="setNow">Now</button>
          <label class="dt-label"><input v-model="tsBatchMode" class="dt-check" type="checkbox" /><span>Batch</span></label>
          <label class="dt-label"><input v-model="tsTicking" class="dt-check" type="checkbox" /><span>Clock</span></label>
        </template>
        <template v-else-if="activeMode === 'bases'">
          <label class="dt-label"
            >Input base
            <select v-model="base" aria-label="Input base" class="dt-select">
              <option v-for="item in INTEGER_BASES" :key="item.base" :value="item.base">{{ item.name }} ({{ item.base }})</option>
            </select>
          </label>
          <span class="dt-option-note">Exact integers · up to 4,096 bits</span>
        </template>
        <template v-else>
          <select v-model="cronZone" class="dt-select" aria-label="Cron timezone">
            <option v-for="z in COMMON_TIMEZONES" :key="z" :value="z">{{ z }}</option>
          </select>
          <button v-for="ex in cronExamples" :key="ex.expr" type="button" class="dt-btn framed" @click="cronExpr = ex.expr">
            {{ ex.label }}
          </button>
        </template>

        <span class="dt-grow" />
        <button
          v-if="activeMode === 'uuid' || activeMode === 'cron'"
          type="button"
          class="dt-btn"
          :aria-pressed="settings"
          @click="settings = !settings"
        >
          <AppIcon name="sliders" :size="15" />Options
        </button>
      </div>

      <div v-if="settings && activeMode === 'uuid'" class="dt-bar dt-options">
        <label class="dt-label">
          <span>Export format</span>
          <select v-model="uuidFormat" class="dt-select" aria-label="Export format">
            <option value="text">Plain text</option>
            <option value="csv">CSV</option>
            <option value="json">JSON array</option>
          </select>
        </label>
        <span class="dt-option-note"
          >UUID v7 embeds a millisecond timestamp prefix. Formatting keeps generated IDs unchanged.</span
        >
      </div>

      <div v-if="settings && activeMode === 'cron'" class="dt-bar dt-options">
        <label class="dt-label">
          <span>Reference time (ISO)</span>
          <input v-model="cronRef" class="dt-input ref-input" type="text" placeholder="Now (UTC)" />
        </label>
        <label class="dt-label">
          <span>Occurrences</span>
          <input v-model.number="cronCount" class="dt-input num-sm" type="number" min="1" max="20" />
        </label>
        <span class="dt-option-note">Preview only — QuireHut never schedules background jobs.</span>
      </div>
    </div>

    <div v-if="errorText" class="dt-bar dt-alert-bar danger" role="alert">
      <AppIcon name="warning" :size="16" />
      <span>{{ errorText }}</span>
    </div>

    <div
      v-if="activeMode === 'timestamp' && tsConverted && tsConverted.ok && tsConverted.warnings.length && !tsBatchMode"
      class="dt-bar dt-alert-bar warning"
    >
      <AppIcon name="info" :size="16" />
      <span>{{ tsConverted.warnings.join(' · ') }}</span>
    </div>

    <div ref="panesEl" class="dt-panes" :style="{ '--split': split + '%' }">
      <!-- Left pane -->
      <div class="dt-pane">
        <div class="dt-bar dt-title">
          <AppIcon name="edit-text" :size="16" />
          <strong>{{
            activeMode === 'regex'
              ? 'Pattern & test text'
              : activeMode === 'uuid'
                ? 'Generated identifiers'
                : activeMode === 'timestamp'
                  ? 'Input time'
                  : activeMode === 'bases'
                    ? 'Integer'
                    : 'Cron expression'
          }}</strong>
        </div>

        <div v-if="activeMode === 'regex'" class="util-form scroll-body">
          <div class="util-row">
            <label class="util-field grow-field">
              <span>Pattern (bounded)</span>
              <input
                id="u04-pattern"
                v-model="regexPattern"
                class="dt-input full-input mono"
                type="text"
                placeholder="order-(\d+)"
              />
            </label>
            <label class="util-field flags-w">
              <span>Flags</span>
              <input id="u04-flags" v-model="regexFlags" maxlength="16" class="dt-input full-input mono" type="text" />
            </label>
          </div>
          <div class="util-field">
            <label for="u04-replace">Replacement preview (optional)</label>
            <div class="util-row">
              <input
                id="u04-replace"
                v-model="regexReplace"
                class="dt-input full-input mono"
                type="text"
                placeholder="id:$1 or id:$<name>"
              />
              <button type="button" class="dt-btn" :disabled="regexReplacePreview === undefined" @click="applyRegexReplace">
                Apply
              </button>
            </div>
          </div>
          <details>
            <summary>Explain common tokens</summary>
            <p class="dt-option-note">
              Enter a JavaScript pattern without enclosing slashes. Search is always global. This guide explains common tokens
              only. Use <code>(?&lt;id&gt;\d+)</code> to capture digits and <code>\k&lt;id&gt;</code> to match them again.
            </p>
            <p class="dt-option-note">
              In replacements, use $&amp; for the match, $1 or $&lt;id&gt; for a group and $$ for a dollar sign. Prefix and suffix
              substitutions are not supported. Apply changes only the test text.
            </p>
            <pre class="result-pre selectable" tabindex="0">{{ explainRegex(regexPattern, regexFlags) }}</pre>
          </details>
          <details>
            <summary>Test assertions</summary>
            <p class="dt-option-note">Enter 0 to check for no matches. Leave a field blank to skip that check.</p>
            <div class="util-row">
              <label class="util-field"
                >Expected count<input v-model="expectedCount" class="dt-input num-sm" inputmode="numeric" maxlength="6"
              /></label>
              <label class="util-field grow-field"
                >Expected first match<input v-model="expectedFirst" class="dt-input full-input mono" maxlength="4096"
              /></label>
            </div>
          </details>
          <label class="util-field fill-field">
            <span>Test text</span>
            <textarea
              id="u04-input"
              v-model="regexText"
              class="dt-textarea bordered mono selectable"
              placeholder="Paste sample text to search…"
            />
          </label>
          <div v-if="regexSegments.length" class="match-highlight selectable" aria-label="Highlighted matches">
            <span v-for="(seg, idx) in regexSegments" :key="idx" :class="seg.hit ? (seg.active ? 'hit-active' : 'hit') : ''">{{
              seg.text
            }}</span>
          </div>
        </div>

        <div v-else-if="activeMode === 'uuid'" class="util-form scroll-body">
          <p class="dt-hint">
            Click <strong>Generate</strong> to create a new batch. Changing case or hyphens keeps the same IDs.
          </p>
          <div v-if="uuidBatch.length" class="uuid-list">
            <div v-for="(id, i) in uuidBatch" :key="i" class="uuid-row">
              <span class="uuid-index">{{ i + 1 }}</span>
              <code class="mono selectable">{{
                formatUuidList([id], { uppercase: uuidUppercase, hyphens: uuidHyphens, format: 'text' })
              }}</code>
              <span class="dt-chip" :class="validateUuidBits(id).valid ? 'valid' : 'invalid'">
                v{{ validateUuidBits(id).version }}
              </span>
              <button type="button" class="dt-btn" @click="copySingleUuid(id)">Copy</button>
            </div>
          </div>
          <div v-else class="dt-blank">
            <b>No IDs generated yet</b>
            <span>Choose v4 (random) or v7 (time-ordered) and click Generate.</span>
          </div>
        </div>

        <div v-else-if="activeMode === 'timestamp'" class="util-form">
          <label class="util-field" :class="{ 'fill-field': tsBatchMode }">
            <span>{{
              tsBatchMode ? 'One timestamp per line (up to 500 rows)' : 'Unix timestamp, ISO 8601, or YYYY-MM-DD HH:mm'
            }}</span>
            <textarea
              v-if="tsBatchMode"
              id="u04-ts"
              v-model="tsInput"
              class="dt-textarea bordered mono selectable"
              placeholder="1735689600&#10;1735689600000&#10;2025-01-01T00:00:00Z"
            />
            <input v-else id="u04-ts" v-model="tsInput" class="dt-input full-input mono" type="text" placeholder="1735689600" />
          </label>
          <button v-if="previousTime" class="dt-btn framed" type="button" data-testid="restore-time" @click="restoreTime">
            Restore previous input
          </button>
          <div v-if="tsTicking" class="dt-hint mono">Current UTC: {{ new Date(tsNow).toISOString() }}</div>
          <p class="dt-option-note">
            Switching units interprets the same text explicitly. DST fall-back times show both offsets; skipped spring-forward
            times report an error.
          </p>
        </div>

        <div v-else-if="activeMode === 'bases'" class="util-form scroll-body">
          <label class="util-field fill-field"
            >Integer to convert
            <textarea
              id="u04-integer"
              v-model="integer"
              class="dt-textarea bordered mono selectable wrap"
              spellcheck="false"
              placeholder="Paste a whole number…"
            />
          </label>
          <span class="dt-option-note">Optional sign and matching prefix (0b, 0o or 0x). Leading zeros are not preserved.</span>
        </div>
        <div v-else class="util-form scroll-body">
          <label class="util-field">
            <span>5 or 6 fields (optional seconds first)</span>
            <input id="u04-cron" v-model="cronExpr" class="dt-input full-input mono" type="text" placeholder="0 9 * * 1-5" />
          </label>
          <p class="dt-option-note">
            [Second] minute hour day month weekday. Use * for any value, lists (1,3), ranges (1-5) or steps (*/10). Months and
            weekdays also accept three-letter names. Sunday is 0 or 7.
          </p>
          <div v-if="cronBuilderEditable" class="cron-grid">
            <label v-if="cronBuilder.second !== undefined" class="util-field"
              ><span>Second</span><input v-model="cronBuilder.second" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
            <label class="util-field"
              ><span>Minute</span><input v-model="cronBuilder.minute" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
            <label class="util-field"
              ><span>Hour</span><input v-model="cronBuilder.hour" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
            <label class="util-field"
              ><span>Day (month)</span
              ><input v-model="cronBuilder.dayOfMonth" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
            <label class="util-field"
              ><span>Month</span><input v-model="cronBuilder.month" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
            <label class="util-field"
              ><span>Day (week)</span
              ><input v-model="cronBuilder.dayOfWeek" class="dt-input full-input mono" @change="applyBuilder"
            /></label>
          </div>
          <p v-else-if="cronExpr" class="dt-option-note">Complex expression kept in text mode so nothing is lost.</p>
          <p v-if="cronRuns && cronRuns.ok" class="dt-option-note">{{ cronRuns.note }}</p>
        </div>
      </div>

      <div
        class="dt-divider"
        role="separator"
        aria-label="Resize input"
        aria-orientation="vertical"
        :aria-valuenow="Math.round(split)"
        tabindex="0"
        @pointerdown="($event.currentTarget as HTMLElement).setPointerCapture($event.pointerId)"
        @pointermove="($event.currentTarget as HTMLElement).hasPointerCapture($event.pointerId) && onDividerDrag($event)"
        @keydown.left.prevent="split = Math.max(26, split - 3)"
        @keydown.right.prevent="split = Math.min(74, split + 3)"
      />

      <!-- Right pane -->
      <div class="dt-pane">
        <div class="dt-bar dt-title">
          <AppIcon name="info" :size="16" />
          <strong>Result</strong>
          <span class="dt-grow" />
          <button type="button" class="dt-btn accent" :disabled="!previewText" data-testid="copy-output-btn" @click="copyOutput">
            <AppIcon name="copy" :size="15" />Copy
          </button>
          <button
            type="button"
            class="dt-btn"
            :disabled="!previewText || saving"
            aria-label="Save…"
            title="Save…"
            data-testid="save-output-btn"
            @click="saveOutput"
          >
            <AppIcon name="save" :size="15" /><span class="word">Save…</span>
          </button>
        </div>

        <div v-if="activeMode === 'regex' && regexResult && regexResult.ok && regexResult.matches.length" class="match-pills">
          <button
            v-for="(m, idx) in regexResult.matches.slice(0, 40)"
            :key="idx"
            type="button"
            class="dt-btn"
            :aria-pressed="selectedMatch === idx"
            @click="selectedMatch = idx"
          >
            #{{ idx + 1 }} @{{ m.index }}
          </button>
        </div>

        <div v-if="activeMode === 'regex' && regexReplacePreview !== undefined" class="replace-box selectable">
          <span class="dt-option-note">Replacement preview:</span>
          <pre v-if="regexReplacePreview" class="mono" tabindex="0">{{ regexReplacePreview }}</pre>
          <span v-else> Empty text</span>
        </div>

        <pre class="dt-textarea selectable result-pre" data-testid="preview-output" tabindex="0">{{
          previewText || (activeMode === 'regex' && regexSearching ? 'Searching…' : 'Run a utility to preview results.')
        }}</pre>
      </div>
    </div>

    <footer class="dt-bar dt-status" role="status" aria-live="polite" data-testid="devtools-status">
      <span v-if="status">{{ status }}</span>
      <span v-else-if="activeMode === 'regex' && regexSearching">Searching…</span>
      <span v-else-if="errorText" class="dt-chip invalid">Check input</span>
      <span v-else class="dt-chip valid">Ready</span>
      <span class="dt-grow" />
      <span v-if="activeMode === 'regex' && regexResult?.ok">
        {{ regexResult.matches.length }} match{{ regexResult.matches.length === 1 ? '' : 'es' }}
        <template v-if="regexResult.truncated"> (truncated)</template>
      </span>
      <span v-else-if="activeMode === 'uuid' && uuidBatch.length">{{ uuidBatch.length }} IDs ({{ uuidVersion }})</span>
      <span v-else-if="activeMode === 'cron' && cronRuns?.ok">{{ cronRuns.runs.length }} upcoming</span>
    </footer>
  </section>
</template>

<style scoped src="./workspace.css"></style>
<style scoped>
.util-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  flex: 1;
  min-height: 0;
}
.scroll-body {
  overflow: auto;
}
.util-row {
  display: flex;
  gap: 8px;
  align-items: center;
}
.util-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--muted);
}
.grow-field {
  flex: 1;
}
.flags-w {
  width: 72px;
  flex: none;
}
.fill-field {
  flex: 1;
  min-height: 120px;
}
.full-input {
  width: 100% !important;
}
.num-sm {
  width: 74px !important;
}
.ref-input {
  width: 210px !important;
}
.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}
.bordered {
  border: 1px solid var(--line) !important;
  border-radius: 8px !important;
  background: var(--sunken) !important;
}
.match-highlight {
  max-height: 120px;
  overflow: auto;
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid var(--line);
  background: var(--sunken);
  white-space: pre-wrap;
  font:
    12.5px / 1.5 ui-monospace,
    SFMono-Regular,
    Menlo,
    Consolas,
    monospace;
}
.hit {
  background: var(--warn-tint);
  color: var(--ink);
  border-radius: 3px;
}
.hit-active {
  background: var(--action);
  color: var(--on-action);
  border-radius: 3px;
}
.match-pills {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--line);
  max-height: 76px;
  overflow: auto;
}
.replace-box {
  padding: 6px 10px;
  border-bottom: 1px solid var(--line);
  background: color-mix(in srgb, var(--tint) 35%, transparent);
  max-height: 110px;
  overflow: auto;
}
.replace-box pre {
  margin: 4px 0 0;
  white-space: pre-wrap;
  font-size: 12px;
}
.uuid-list {
  display: grid;
  gap: 6px;
}
.uuid-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 4px 8px;
  border-radius: 8px;
  border: 1px solid var(--line);
  background: var(--sunken);
}
.uuid-row code {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: 12px;
}
.uuid-index {
  color: var(--muted);
  font-size: 11px;
  width: 22px;
  text-align: right;
}
.cron-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(90px, 1fr));
  gap: 8px;
}
.result-pre {
  white-space: pre-wrap;
  word-break: break-word;
}
</style>
