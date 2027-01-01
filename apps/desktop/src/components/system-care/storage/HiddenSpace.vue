<script setup lang="ts">
import { computed, inject, ref, watch } from 'vue';
import type { CareFolder } from '@/bindings/CareFolder';
import { bytes, exact } from '@/lib/format';
import { call } from '@/lib/bridge';
import { settings } from '@/lib/store';
import { reviewAccess } from '@/lib/system-care/review';
import { useCarePlan } from '@/lib/system-care/sharedPlan';
import {
  answers,
  places,
  hiddenAmount,
  type Answer,
  type Place,
  describe,
  towardHiddenGoal,
} from '@/lib/system-care/storage/hidden';
import { coverage } from '@/lib/system-care/storage/drive';
import { appArtwork } from '@/lib/system-care/performance/accuracy';
import type { SystemCareContext } from '@/lib/system-care/contract';
import NativeAppIcon from '../NativeAppIcon.vue';
import CareIcon from '../CareIcon.vue';
import ManagedStorage from './ManagedStorage.vue';
import PhoneFiles from './PhoneFiles.vue';

const props = defineProps<{
  context: SystemCareContext;
  drive: CareFolder | null;
  initial: string;
  remaining: number;
  loading: boolean;
}>();
const emit = defineEmits<{ back: []; large: []; navigate: [section: 'apps' | 'cleanup', task: string] }>();
const plan = useCarePlan();
const permissions = inject(reviewAccess, null);
const web = computed(() => props.context.snapshot?.platform ?? '');
const mac = computed(() => web.value === 'macos');
const labels = computed(() => ({
  safe: 'Safe to clear',
  choice: 'Your choice',
  app: 'Clear it in its app',
  leave: mac.value ? 'Leave it to your Mac' : 'Leave it to your computer',
}));
const chart = computed(() => coverage(props.drive));
const facts = computed(() => props.drive?.space);
const amount = computed(() => hiddenAmount(props.drive));
const filter = ref<Answer>();
const key = ref('');
const more = ref(false);
const busy = ref(false);
const message = ref('');
const icons = computed(() => appArtwork(props.context.checkedApps));
function artwork(row: Place) {
  return icons.value(row.name.split(' · ')[0] ?? row.name);
}
const rows = computed(() => {
  const groups = plan && ['results', 'review'].includes(plan.run.stage.value) ? plan.groups.value : [];
  const all = places(props.drive, groups, web.value);
  const scope = props.drive?.rows.find((r) => r.name === props.initial);
  if (!scope || !chart.value?.reliable) return all;
  const matching = all.filter((p) => p.category === scope.name);
  const rest = (scope.allocated ?? 0) - matching.reduce((n, r) => n + r.allocated, 0);
  if (rest > 0)
    matching.push(
      describe(
        { kind: 'visible', category: scope.name, name: scope.name, logical: scope.logical, files: scope.files, allocated: rest },
        [],
        web.value,
      ),
    );
  return matching.sort((a, b) => b.allocated - a.allocated);
});
const scoped = computed(() => !!props.drive?.rows.some((r) => r.name === props.initial));
const sum = (list: Place[]) => list.reduce((n, r) => n + r.allocated, 0);
const actionable = computed(() => rows.value.reduce((n, row) => n + (row.review?.bytes ?? 0), 0));
const amounts = computed(() =>
  answers.map((id) => ({ id, amount: sum(rows.value.filter((p) => p.kind !== 'unknown' && p.answer === id)) })),
);
const filtered = computed(() => rows.value.filter((p) => !filter.value || p.answer === filter.value));
const small = computed(() => filtered.value.filter((r) => r.allocated < 5e8 && r.kind !== 'unknown'));
const collapsed = computed(
  () =>
    small.value.length > 1 &&
    filtered.value.some((r) => r.kind !== 'unknown' && r.allocated >= 5e8) &&
    !more.value &&
    !plan?.detailed?.value,
);
const main = computed(() => filtered.value.filter((r) => r.kind !== 'unknown' && (!collapsed.value || r.allocated >= 5e8)));
const unknown = computed(() => filtered.value.find((r) => r.kind === 'unknown'));
const active = computed(
  () =>
    filtered.value.find((p) => p.key === key.value) ??
    filtered.value.find((p) => p.answer === 'safe' || p.answer === 'choice') ??
    filtered.value[0],
);
const access = computed(
  () =>
    !!permissions &&
    !!chart.value &&
    chart.value.unknown > chart.value.used * 0.1 &&
    !props.loading &&
    mac.value &&
    settings.careFolderChoice === true,
);
const guidance = computed(() => towardHiddenGoal(rows.value, props.remaining)[0]);
watch(
  () => active.value?.key,
  () => {
    message.value = '';
  },
);
watch(
  () => props.initial,
  (id) => {
    if (id === 'unknown') key.value = 'unknown|Not identified';
    if (id === 'goal' && guidance.value) key.value = guidance.value.key;
  },
  { immediate: true },
);
function choose(id: Answer) {
  filter.value = filter.value === id ? undefined : id;
  key.value = '';
  more.value = false;
}
async function act(row: Place) {
  if (busy.value || !props.context.visible || props.context.busy) return;
  const action = row.action;
  if (row.kind === 'unknown' && access.value) return permissions?.('protected');
  if (action === 'review' && row.review) return plan?.review(row.review.ids);
  if (action === 'apps') return emit('navigate', 'apps', 'app');
  if (action === 'project') return emit('navigate', 'cleanup', 'extra');
  if (action === 'large') return emit('large');
  if (action === 'leave') return emit('back');
  if (action === 'folder' || action === 'systemApp' || action === 'settings') return invoke(action, row.kind);
}
async function invoke(action: 'settings' | 'folder' | 'systemApp', kind = '') {
  if (busy.value || !props.context.visible || props.context.busy) return;
  busy.value = true;
  message.value = '';
  try {
    if (action === 'settings') await call('careStorageSettings');
    else await call('careHiddenFolder', { kind });
  } catch {
    message.value = 'Couldn’t open this place. Check its availability and permissions.';
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <section class="hidden-space" data-testid="sc-hidden" aria-label="Hidden space">
    <div class="top">
      <div>
        <button class="back" data-testid="sc-hidden-back" @click="emit('back')">‹ Space Map</button>
        <h2>
          {{
            scoped
              ? initial
              : amount
                ? bytes(amount) + ' in hidden places'
                : loading
                  ? 'Measuring hidden places…'
                  : 'Hidden space'
          }}
        </h2>
        <p v-if="scoped">{{ bytes(sum(rows)) }} measured in this area.</p>
        <p v-else-if="loading" role="status">Still measuring. Amounts may change.</p>
        <p v-else-if="settings.careFolderChoice !== true">Personal folders are off. Change this in Always leave.</p>
        <p v-else-if="chart?.reliable">
          {{ bytes(facts?.visible ?? chart.identified - amount) }} visible · {{ bytes(chart.unknown) }} not identified
        </p>
        <p v-else>Couldn’t match these amounts to the drive. Check again.</p>
      </div>
      <div class="chosen" role="status">
        <strong>{{ bytes(actionable) }}</strong>in files to review
      </div>
    </div>
    <div class="bars" aria-label="Filter by action">
      <button
        v-for="bar in amounts"
        :key="bar.id"
        :class="bar.id"
        :aria-pressed="filter === bar.id"
        :disabled="!bar.amount"
        @click="choose(bar.id)"
      >
        <i></i><span>{{ labels[bar.id] }}</span
        ><strong>{{ bytes(bar.amount) }}</strong>
      </button>
    </div>
    <div class="split">
      <div class="places scroll" aria-label="Measured places">
        <button v-for="row in main" :key="row.key" class="place" :aria-pressed="active?.key === row.key" @click="key = row.key">
          <NativeAppIcon v-if="artwork(row)" :token="artwork(row)" :name="row.name" :size="48" />
          <CareIcon v-else :name="row.icon" />
          <span class="name"
            ><bdi>{{ row.name }}</bdi
            ><small :class="row.answer">{{ labels[row.answer] }}</small></span
          ><strong :title="exact(row.allocated)">{{ bytes(row.allocated) }}</strong>
        </button>
        <button v-if="collapsed" data-testid="sc-smaller-places" class="place" @click="more = true">
          <CareIcon name="folder" /><span class="name"
            >Smaller places<small>Show {{ small.length }} places</small></span
          ><strong>{{ bytes(sum(small)) }}</strong>
        </button>
        <button v-if="unknown" class="place last" :aria-pressed="active?.key === unknown.key" @click="key = unknown.key">
          <CareIcon name="package" /><span class="name"
            >Not identified<small class="leave">{{ labels.leave }}</small></span
          ><strong>{{ bytes(unknown.allocated) }}</strong>
        </button>
        <p v-if="!rows.length">{{ loading ? 'Checking folders…' : 'No amount to show for this check.' }}</p>
      </div>
      <article v-if="active" aria-label="Help me decide" class="explain scroll" :class="active.answer">
        <header>
          <NativeAppIcon v-if="artwork(active)" :key="active.key" :token="artwork(active)" :name="active.name" :size="72" />
          <CareIcon v-else :key="active.key" :name="active.icon" />
          <div>
            <h3>{{ active.name }}</h3>
            <strong>{{ bytes(active.allocated) }}</strong> on disk<span class="tag">{{ labels[active.answer] }}</span>
          </div>
        </header>
        <p v-if="active.review">
          <strong>{{ bytes(active.review.bytes) }}</strong> in files to review. File size can differ from space on disk.
        </p>
        <dl>
          <dt>What is it?</dt>
          <dd>{{ active.what }}</dd>
          <dt>What happens if it goes?</dt>
          <dd>{{ active.effect }}</dd>
          <dt>Does it come back?</dt>
          <dd>{{ active.returns }}</dd>
        </dl>
        <p v-if="active.modified">Last changed {{ new Date(active.modified).toLocaleDateString() }}</p>
        <PhoneFiles
          v-if="context.snapshot?.platform !== 'linux' && (active.kind === 'backups' || (mac && active.kind === 'simulators'))"
          :key="active.kind"
          :kind="active.kind === 'backups' ? 'backups' : 'support'"
          :enabled="context.visible && !context.busy"
          :mac="mac"
        />
        <template v-if="active.kind === 'unknown'">
          <p v-if="chart?.unknown">{{ bytes(chart.unknown) }} not identified</p>
          <p v-if="facts?.reasons.length">Unavailable · {{ facts.reasons.join(', ') }}</p>
          <p v-if="facts?.cloud">{{ facts.cloud }} cloud entries skipped</p>
          <p v-if="access">Mail and Messages may need Full Disk Access. Review the setting, then recheck.</p>
        </template>
        <p v-if="remaining && guidance?.key === active.key">
          You need {{ bytes(remaining) }} more. Actual savings depend on your choices.
        </p>
        <p v-if="plan?.detailed?.value && active.folder">
          <bdi>{{ active.folder }}</bdi>
        </p>
        <p v-if="message" role="status">{{ message }}</p>
        <p v-if="active.action === 'linux'">
          Check this in your system’s software manager. It can tell you which items are still needed.
        </p>
        <ManagedStorage
          v-if="active.action === 'linux'"
          platform="linux"
          :enabled="context.visible && !context.busy"
          :rows="drive?.rows ?? []"
        />
        <button
          v-else
          class="primary-action"
          data-testid="sc-hidden-action"
          :disabled="context.busy || busy"
          @click="act(active)"
        >
          {{ active.kind === 'unknown' && access ? 'Review permissions' : active.button }}
        </button>
        <small>{{ active.review ? 'Opening the review keeps your choices.' : 'Nothing is deleted here.' }}</small>
      </article>
    </div>
  </section>
</template>
<style scoped>
.hidden-space {
  display: grid;
  grid-template-rows: auto auto minmax(0, 1fr);
  gap: clamp(10px, 1.3cqw, 20px);
  height: 100%;
  min-height: 388px;
  color: white;
}
.top,
.bars,
.split,
.place,
header {
  display: flex;
  align-items: center;
  gap: clamp(8px, 1.1cqw, 20px);
}
.top {
  justify-content: space-between;
}
button {
  color: inherit;
  text-align: left;
  background: transparent;
  border: 0;
  font: inherit;
  cursor: pointer;
}
.back {
  font-size: clamp(13px, 1.45cqw, 18px);
  padding: 3px 0;
}
h2,
h3,
p,
dl,
dd {
  margin: 0;
}
h2 {
  font: 550 clamp(21px, 3.55cqw, 50px)/1.07 var(--display);
  letter-spacing: -0.04em;
  margin: 3px 0 5px;
}
.chosen {
  display: grid;
  justify-items: end;
  white-space: nowrap;
}
.chosen strong {
  font: 550 clamp(22px, 2.7cqw, 42px)/1.15 var(--display);
  color: #89fed0;
}
strong {
  font-weight: 550;
  white-space: nowrap;
}
.safe {
  --answer: #82f6c6;
}
.choice {
  --answer: #ffd376;
}
.app {
  --answer: #95d8ff;
}
.leave {
  --answer: #c4d2db;
}
.bars {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  align-items: stretch;
}
.bars button {
  border-radius: 16px;
  background: #002a4299;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 4px 8px;
  padding: clamp(8px, 1.05cqw, 16px);
  font-size: clamp(13px, 1.22cqw, 18px);
  font-weight: 500;
  line-height: 1.15;
}
.bars i {
  flex-basis: 100%;
  background: var(--answer);
  border-radius: 8px;
  height: 7px;
  margin-bottom: 3px;
}
.bars button:disabled {
  opacity: 0.68;
  cursor: default;
}
.split {
  min-height: 0;
  align-items: stretch;
  gap: 2.1cqw;
}
.places {
  flex: 1.5;
  display: flex;
  flex-direction: column;
  min-width: 0;
  gap: 8px;
  padding: 2px;
  overflow: auto;
}
.place {
  width: 100%;
  border: 1px solid #ffffff4a;
  border-radius: 16px;
  padding: clamp(6px, 0.8cqw, 13px) 1.4cqw;
  background: #ffffff13;
  flex: none;
}
.place img {
  width: clamp(42px, 4.6cqw, 68px);
}
.name {
  flex: 1;
  min-width: 0;
  font-size: clamp(15px, 1.7cqw, 24px);
  font-weight: 500;
  overflow-wrap: anywhere;
}
.place strong {
  font-size: clamp(15px, 1.65cqw, 24px);
}
.name small {
  display: block;
  font-weight: 400;
  font-size: clamp(12px, 1.24cqw, 18px);
}
.name small:before {
  display: inline-block;
  content: '';
  width: 0.67em;
  height: 0.67em;
  margin-right: 0.42em;
  border-radius: 50%;
  background: var(--answer, #d4e4ee);
}
button[aria-pressed='true'] {
  box-shadow: inset 0 0 0 2px #87ffd3;
  background: #ffffff32;
}
button:not(:disabled):hover {
  background: #ffffff24;
}
.explain {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: clamp(10px, 1.8cqh, 20px);
  background: #002c44b8;
  border-radius: 22px;
  padding: clamp(14px, 1.8cqw, 30px);
  overflow: auto;
  font-size: clamp(14px, 1.52cqw, 21px);
  line-height: 1.28;
}
.explain header {
  font: 550 clamp(18px, 2.1cqw, 31px)/1.15 var(--display);
  overflow-wrap: anywhere;
}
.explain header img {
  width: clamp(52px, 7cqw, 108px);
}
h3 {
  font: inherit;
  letter-spacing: -0.03em;
}
.tag {
  display: block;
  width: fit-content;
  font: 550 clamp(12px, 1.2cqw, 17px)/1.2 var(--body);
  padding: 4px 10px;
  border-radius: 99px;
  background: var(--answer);
  color: #092337;
  margin-top: 6px;
}
dt {
  font-weight: 500;
  color: #9ce8ff;
  font-size: 0.88em;
  margin: 1em 0 0.2em;
}
dt:first-child {
  margin-top: 0;
}
.explain p,
.top p,
.chosen {
  font-size: clamp(13px, 1.38cqw, 18px);
}
.explain .primary-action {
  background: white;
  color: #063e59;
  padding: 12px;
  border-radius: 14px;
  font-weight: 550;
  text-align: center;
  margin-top: auto;
}
.explain .primary-action:hover {
  background: #b4ffdf;
}
.explain > small {
  text-align: center;
  font-size: 0.79em;
}
:global(:root[data-theme='contrast'] .hidden-space :is(button, article)) {
  background: black;
  color: white;
  border: 1px solid white;
}
@container (max-width:680px) {
  .split {
    flex-direction: column;
  }
  .places,
  .explain {
    min-height: 225px;
    flex: auto;
  }
  .split,
  .hidden-space {
    height: auto;
  }
  .bars {
    grid-template-columns: repeat(2, 1fr);
  }
}
</style>
