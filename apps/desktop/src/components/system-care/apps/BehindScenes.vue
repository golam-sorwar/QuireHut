<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { AppObservation } from '@/bindings/AppObservation';
import type { CareLoginItem } from '@/bindings/CareLoginItem';
import type { CareOrphans } from '@/bindings/CareOrphans';
import { bytes } from '@/lib/format';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';
import { assess, answers, guides, type SceneItem, type Answer } from '@/lib/system-care/apps/behind';
import { sourceGap } from '@/lib/system-care/apps/summary';
import { call } from '@/lib/bridge';
import CareIcon from '../CareIcon.vue';
import NativeAppIcon from '../NativeAppIcon.vue';
import AppIcon from '@/components/AppIcon.vue';

const props = defineProps<{ context: SystemCareContext; inventory: AppsInventory | null; loading: boolean; error: string }>();
const emit = defineEmits<{ request: [request: SystemCareRequest]; inspect: [entry: AppObservation]; refresh: [] }>();
const platform = computed(() => props.context.snapshot?.platform ?? '');
const scope = ref<Answer | 'guides'>();
const key = ref('');
const expanded = ref(false);
const busy = ref(false);
const message = ref('');
const loginItems = ref<CareLoginItem[] | null>(null);
const loginBusy = ref(false);
const loginNote = ref('');
const cautionConfirm = ref<string>('');
const orphans = ref<CareOrphans | null>(null);
const orphanPicks = ref<string[]>([]);
const orphanNote = ref('');
async function loadLoginItems() {
  if (loginBusy.value) return;
  loginBusy.value = true;
  loginNote.value = '';
  try {
    loginItems.value = await call('careLoginItems');
  } catch {
    loginNote.value = 'Could not read your account login items.';
  } finally {
    loginBusy.value = false;
  }
}
async function toggleLogin(item: CareLoginItem) {
  if (!item.controllable || loginBusy.value) return;
  if (item.enabled && item.caution && cautionConfirm.value !== item.token) {
    cautionConfirm.value = item.token;
    loginNote.value = item.cautionReason ?? 'This looks like a security, backup or sync tool. Click again to confirm.';
    return;
  }
  cautionConfirm.value = '';
  loginBusy.value = true;
  loginNote.value = '';
  try {
    const next = await call('careSetLoginItem', { token: item.token, enabled: !item.enabled });
    item.enabled = next;
    loginNote.value = next ? `Turned ${item.name} back on.` : `Turned ${item.name} off. You can turn it back on anytime.`;
  } catch {
    loginNote.value = `Could not change ${item.name}. Use system Login Items instead.`;
  } finally {
    loginBusy.value = false;
  }
}
async function scanOrphans() {
  if (loginBusy.value) return;
  loginBusy.value = true;
  orphanNote.value = '';
  orphanPicks.value = [];
  try {
    orphans.value = await call('careOrphans');
  } catch {
    orphanNote.value = 'Could not scan for orphaned files.';
  } finally {
    loginBusy.value = false;
  }
}
function toggleOrphan(token: string) {
  orphanPicks.value = orphanPicks.value.includes(token)
    ? orphanPicks.value.filter((t) => t !== token)
    : [...orphanPicks.value, token];
}
async function trashOrphans() {
  if (!orphanPicks.value.length || loginBusy.value) return;
  loginBusy.value = true;
  try {
    const res = await call('careTrashOrphans', { tokens: orphanPicks.value });
    const count = res.filter((r) => r.status === 'trashed').length;
    orphanNote.value = `Moved ${count} orphaned item(s) to Trash. Space returns when you empty Trash.`;
    orphans.value = await call('careOrphans');
    orphanPicks.value = [];
  } catch {
    orphanNote.value = 'Could not move selected orphaned files to Trash.';
  } finally {
    loginBusy.value = false;
  }
}
const shown = ref(48);
const rows = computed(() => [
  ...assess(props.inventory, platform.value),
  ...guides(platform.value, props.inventory, props.context.drive),
]);
const chips = computed(() =>
  (Object.keys(answers) as Answer[]).map((id) => ({
    id,
    label: answers[id],
    count: rows.value.filter((r) => r.answer === id).length,
  })),
);
const ordered = computed(() => [
  ...rows.value.filter((r) => r.answer === 'look'),
  ...rows.value.filter((r) => r.answer === 'fine' || r.answer === 'managed'),
  ...rows.value.filter((r) => !r.answer),
]);
const filtered = computed(() =>
  scope.value === 'guides'
    ? guides(platform.value, props.inventory, props.context.drive)
    : ordered.value.filter((r) => !scope.value || r.answer === scope.value),
);
const active = computed(() => filtered.value.find((r) => r.key === key.value) ?? filtered.value[0]);
const enabled = computed(() => props.context.visible && !props.context.busy && !props.loading && !busy.value);
const partial = computed(
  () =>
    !props.inventory?.sources.some((s) => s.state === 'checked') ||
    props.inventory.sources.some((s) => s.kind !== 'data' && sourceGap(s)),
);
const detail = ref<HTMLElement>();
const list = ref<HTMLElement>();
watch([() => props.inventory, () => props.context.revision], () => {
  scope.value = undefined;
  key.value = '';
  shown.value = 48;
  expanded.value = false;
  message.value = '';
});
watch(scope, () => {
  key.value = '';
  shown.value = 48;
  if (list.value) list.value.scrollTop = 0;
});
watch(active, () => {
  message.value = '';
  expanded.value = false;
  if (detail.value) detail.value.scrollTop = 0;
});
async function act(row: SceneItem) {
  if (!enabled.value || active.value !== row) return;
  const action = row.action;
  if (action === 'steps' || action === 'compare') {
    expanded.value = !expanded.value;
    return;
  }
  if (action === 'entry' && row.entry) return emit('inspect', row.entry);
  if (action === 'hidden') return emit('request', { type: 'navigate', section: 'storage', task: 'hidden' });
  if (action === 'settings') return emit('request', { type: 'navigate', section: 'privacy', task: 'permissions' });
  busy.value = true;
  try {
    if (action === 'show' && row.reveal) await call('careAppReveal', { token: row.reveal });
    else if (action === 'startup' || action === 'apps') await call('careManage', { startup: action === 'startup' });
    else if (action === 'privacy') await call('carePrivacySettings');
    else if (action === 'trash') await call('careOpenTrash');
    else return;
    if (active.value === row) message.value = 'Check the system window. Nothing was changed here.';
  } catch {
    if (active.value === row) message.value = 'Couldn’t open this location. Check the system settings or refresh the list.';
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <section class="behind" aria-label="Behind the scenes" data-testid="sc-behind">
    <div class="top">
      <span role="status">{{
        loading
          ? 'Checking your apps…'
          : error || (partial ? 'Some places couldn’t be checked.' : 'Only the entries seen in this check are shown.')
      }}</span>
      <button
        type="button"
        class="again guides"
        :aria-pressed="scope === 'guides'"
        data-testid="sc-behind-guides"
        @click="scope = scope === 'guides' ? undefined : 'guides'"
      >
        <AppIcon name="info" :size="16" />{{ scope === 'guides' ? 'See findings' : 'More to check' }}
      </button>
      <button type="button" class="again" :disabled="!enabled" @click="loadLoginItems">Your login items</button>
      <button type="button" class="again" :disabled="!enabled" @click="scanOrphans">Find orphaned files</button>
      <button type="button" class="again" :disabled="!enabled" @click="emit('refresh')">
        <AppIcon name="retry" :size="16" />Check again
      </button>
    </div>
    <section v-if="loginItems" class="explain" data-testid="sc-login-items">
      <div class="top">
        <strong>Your account login items</strong>
        <button type="button" class="again" @click="loginItems = null">Close</button>
      </div>
      <p v-if="loginNote" role="status">{{ loginNote }}</p>
      <p v-if="!loginItems.length">No controllable user login items found. Open system Login Items for system-managed entries.</p>
      <div v-for="item in loginItems" :key="item.token" class="item">
        <span class="words">
          <bdi>{{ item.name }}</bdi>
          <small
            >{{ item.source }} · {{ item.enabled ? 'On' : 'Off'
            }}<template v-if="item.caution"> · Security/backup/sync</template></small
          >
        </span>
        <button type="button" class="again" :disabled="loginBusy || !item.controllable" @click="toggleLogin(item)">
          {{ cautionConfirm === item.token ? 'Confirm turn off' : item.enabled ? 'Turn off' : 'Turn back on (Undo)' }}
        </button>
      </div>
    </section>
    <section v-if="orphans" class="explain" data-testid="sc-orphans">
      <div class="top">
        <strong>Orphaned app files</strong>
        <button type="button" class="again" @click="orphans = null">Close</button>
      </div>
      <p v-if="!orphans.complete">
        Some app folders could not be checked ({{ orphans.skippedLocations.join(', ') }}). Every item is marked Not sure with no
        action.
      </p>
      <p v-if="orphanNote" role="status">{{ orphanNote }}</p>
      <p v-if="!orphans.items.length">No orphaned reverse-DNS app folders found.</p>
      <div v-for="(item, idx) in orphans.items" :key="idx" class="item">
        <input
          v-if="item.canTrash && item.token"
          type="checkbox"
          :checked="orphanPicks.includes(item.token)"
          :aria-label="'Select orphan ' + item.name"
          @change="toggleOrphan(item.token)"
        />
        <span class="words">
          <bdi>{{ item.name }}</bdi>
          <small>{{ item.category }} · {{ bytes(item.bytes) }} · {{ item.status }}</small>
        </span>
      </div>
      <button v-if="orphans.complete && orphanPicks.length" type="button" class="go" :disabled="loginBusy" @click="trashOrphans">
        Move selected to Trash
      </button>
    </section>
    <div class="filters" aria-label="Filter by assessment" role="group">
      <button
        v-for="chip in chips"
        type="button"
        :class="chip.id"
        :key="chip.id"
        :aria-pressed="scope === chip.id"
        :disabled="!chip.count"
        @click="scope = scope === chip.id ? undefined : chip.id"
      >
        <i></i>{{ chip.label }} <b>{{ chip.count }}</b>
      </button>
    </div>
    <div class="split">
      <div class="items scroll" ref="list" aria-label="Findings and guides">
        <button
          v-for="row in filtered.slice(0, shown)"
          :key="row.key"
          type="button"
          :class="['item', row.answer]"
          :aria-pressed="active?.key === row.key"
          @click="key = row.key"
        >
          <NativeAppIcon v-if="row.artwork" :token="row.artwork" :name="row.name" :size="44" />
          <CareIcon v-else :name="row.icon" />
          <span class="words"
            ><bdi>{{ row.name }}</bdi
            ><small>{{ row.reason }}</small></span
          >
          <span v-if="row.answer" class="rating">{{ answers[row.answer] }}</span><AppIcon v-else name="chevron" :size="16" />
        </button>
        <button type="button" v-if="filtered.length > shown" class="again" @click="shown += 48">Show more</button>
      </div>
      <article v-if="active" aria-label="Help me decide" :class="active.answer" class="explain scroll" ref="detail">
        <header>
          <NativeAppIcon v-if="active.artwork" :name="active.name" :token="active.artwork" :size="60" /><CareIcon
            v-else
            :name="active.icon"
          />
          <div>
            <small>Help me decide</small>
            <h3>
              <bdi>{{ active.name }}</bdi>
            </h3>
          </div>
        </header>
        <dl>
          <dt>What is it?</dt>
          <dd>{{ active.what }}</dd>
          <dt>Who does it belong to?</dt>
          <dd>{{ active.owner }}</dd>
          <dt>What happens if I turn it off?</dt>
          <dd>{{ active.effect }}</dd>
        </dl>
        <ul v-if="expanded && active.steps" data-testid="sc-behind-steps">
          <li v-for="(step, i) in active.steps" :key="i">{{ step }}</li>
        </ul>
        <p v-if="message" role="status">{{ message }}</p>
        <button
          type="button"
          data-testid="sc-behind-action"
          class="go"
          :disabled="!enabled"
          :aria-expanded="active.steps ? expanded : undefined"
          @click="act(active)"
        >
          {{ expanded ? 'Hide details' : active.button }}
        </button>
      </article>
    </div>
  </section>
</template>
<style scoped>
.behind {
  display: grid;
  grid-template-rows: auto auto minmax(0, 1fr);
  height: clamp(460px, 66cqh, 840px);
  gap: clamp(9px, 1.3cqw, 20px);
  color: var(--ink);
  font: 400 clamp(14px, 1.35cqw, 19px)/1.35 var(--body);
}
.top,
.filters button,
.item,
header,
.again {
  display: flex;
  align-items: center;
  gap: clamp(8px, 1cqw, 18px);
}
.top {
  justify-content: space-between;
  flex-wrap: wrap;
  color: var(--muted);
}
.guides {
  margin-left: auto;
}
.top > span {
  flex: 1;
  min-width: 120px;
}
button {
  font: inherit;
  color: inherit;
  text-align: left;
  cursor: pointer;
  background: transparent;
  border: 0;
}
button:disabled {
  opacity: 0.66;
  cursor: default;
}
button:not(:disabled):hover {
  background: color-mix(in srgb, var(--ink) 12%, transparent);
}
button[aria-pressed='true'] {
  box-shadow: inset 0 0 0 2px var(--mint, var(--action));
  background: color-mix(in srgb, var(--ink) 12%, var(--panel));
}
.again {
  padding: 7px 10px;
  border-radius: 12px;
  white-space: nowrap;
}
.look {
  --answer: #ffd376;
}
.managed {
  --answer: #ccdaee;
}
.fine {
  --answer: #87f5cf;
}
.filters,
.split {
  display: grid;
  gap: 1.4cqw;
  min-height: 0;
}
.filters {
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
.filters button {
  font-weight: 500;
  flex-wrap: wrap;
  background: var(--panel);
  border-radius: 16px;
  padding: clamp(9px, 1.15cqw, 18px);
}
.filters i {
  flex-basis: 100%;
  height: 6px;
  border-radius: 12px;
  background: var(--answer);
}
.filters b {
  margin-left: auto;
  font: 550 1.24em/1 var(--display);
}
.split {
  grid-template-columns: minmax(0, 1.27fr) minmax(0, 1fr);
}
.items,
.explain {
  overflow: auto;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 9px;
}
.items {
  padding: 2px;
}
.item {
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 17px;
  padding: clamp(8px, 0.86cqw, 14px);
  width: 100%;
  flex: none;
}
.item img {
  width: clamp(40px, 4.6cqw, 65px);
}
.words {
  flex: 1;
  min-width: 0;
  font: 500 clamp(15px, 1.53cqw, 23px)/1.25 var(--body);
  overflow-wrap: anywhere;
}
.words small,
header small {
  display: block;
  color: var(--muted);
  font: 400 0.82em/1.3 var(--body);
}
.rating {
  font-size: 0.84em;
  border-radius: 14px;
  background: var(--answer);
  color: #082640;
  font-weight: 500;
  padding: 4px 9px;
}
.explain {
  padding: clamp(14px, 1.75cqw, 28px);
  background: var(--edge, var(--panel));
  border: 1px solid var(--line);
  border-radius: 22px;
  gap: 1.5cqh;
  overflow-wrap: anywhere;
}
h3,
dl,
dd,
p,
ul {
  margin: 0;
}
ul {
  padding-inline-start: 1.15em;
}
li + li {
  margin-top: 5px;
}
h3 {
  font: 550 clamp(19px, 2.4cqw, 34px)/1.14 var(--display);
  letter-spacing: -0.03em;
}
header img {
  width: clamp(55px, 6.6cqw, 94px);
}
dt {
  font-weight: 500;
  color: var(--answer, var(--mint, var(--action)));
  margin: 1em 0 0.24em;
  font-size: 0.95em;
}
.go {
  margin-top: auto;
  color: #093364;
  background: white;
  text-align: center;
  padding: 12px;
  border-radius: 14px;
  font-weight: 550;
}
.go:not(:disabled):hover {
  background: #b4ffdf;
}
:global(:root[data-theme='contrast'] .behind :is(button, article)) {
  background: black;
  color: white;
  border: 1px solid white;
}
@container (max-width:730px) {
  .split {
    grid-template-columns: 1fr;
  }
  .behind {
    height: auto;
  }
  .items {
    max-height: 270px;
  }
  .explain {
    min-height: 290px;
  }
  .filters button {
    gap: 4px;
  }
  .rating {
    max-width: 76px;
  }
  .top {
    align-items: flex-start;
  }
}
</style>
