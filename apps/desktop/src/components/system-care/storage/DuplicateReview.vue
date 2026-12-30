<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';
import type { CareDuplicates } from '@/bindings/CareDuplicates';
import { settings } from '@/lib/store';
import { useCarePlan } from '@/lib/system-care/sharedPlan';
import AppIcon from '@/components/AppIcon.vue';
import PhotoCompare from './PhotoCompare.vue';
import { call } from '@/lib/bridge';
import { bytes, exact, plural } from '@/lib/format';
import type { SystemCareContext, SystemCareRequest } from '@/lib/system-care/contract';

const props = defineProps<{ context: SystemCareContext }>();
const emit = defineEmits<{ request: [request: SystemCareRequest] }>();
const plan = useCarePlan();
const keep = ref<Record<number, string>>({});
const picks = ref<Record<number, string[]>>({});
const canReview = computed(
  () => !!plan && report.value?.exact.some((group) => group.members.filter((member) => member.token).length >= 2),
);
const photos = ref(false);
const pending = ref('');
const message = ref('');
const report = shallowRef<CareDuplicates | null>(null);
const difference = ref(14);
const blurred = ref(true);
const search = ref('');
const sort = ref<'copies' | 'size' | 'count'>('copies');
const exactGroups = computed(() => {
  const q = search.value.trim().toLocaleLowerCase();
  const data = (report.value?.exact ?? []).map((group, index) => ({ group, index, extra: group.bytes * (group.count - 1) }));
  const value = (entry: (typeof data)[number]) =>
    sort.value === 'size' ? entry.group.bytes : sort.value === 'count' ? entry.group.count : entry.extra;
  return data
    .filter(
      ({ group }) =>
        !q ||
        group.members.some((item) => item.name.toLocaleLowerCase().includes(q) || item.folder?.toLocaleLowerCase().includes(q)),
    )
    .sort((a, b) => value(b) - value(a));
});
const copyTotal = computed(() => exactGroups.value.reduce((sum, entry) => sum + entry.extra, 0));

const similar = computed(() =>
  (report.value?.similar ?? [])
    .map((group) => group.filter((photo) => photo.difference <= difference.value))
    .filter((group) => group.length > 1),
);

function clear() {
  const id = pending.value;
  pending.value = '';
  report.value = null;
  keep.value = {};
  picks.value = {};
  message.value = '';
  difference.value = 14;
  blurred.value = true;
  search.value = '';
  sort.value = 'copies';
  if (id) void call('cancelSystemCare', { id }).catch(() => {});
}

function chooseKeeper(index: number, token: string) {
  keep.value[index] = token;
  picks.value[index] = [];
}
function mark(index: number, token: string) {
  const values = picks.value[index] ?? [];
  picks.value[index] = values.includes(token) ? values.filter((t) => t !== token) : [...values, token];
}
const choices = computed(() =>
  exactGroups.value.flatMap(({ index, group }) => {
    const keeper = keep.value[index];
    const extra = picks.value[index] ?? [];
    if (!keeper || !extra.length) return [];
    const tokens = [keeper, ...extra];
    return tokens.every((token) => group.members.some((item) => item.token === token)) ? [tokens] : [];
  }),
);
const count = computed(() => choices.value.reduce((sum, g) => sum + g.length, 0));
const activeGrant = computed(() => report.value?.grant ?? props.context.folder?.grant ?? '');
watch(
  search,
  () => {
    picks.value = {};
  },
  { flush: 'sync' },
);
async function review() {
  const { visible, busy } = props.context;
  const grant = activeGrant.value;
  const [members, ...additional] = choices.value;
  const size = count.value;
  const extras = size - choices.value.length;
  if (
    !grant ||
    !visible ||
    busy ||
    !members ||
    pending.value ||
    !plan ||
    size > 128 ||
    new Set(choices.value.flat()).size !== size
  )
    return;
  const id = crypto.randomUUID();
  message.value = '';
  pending.value = id;
  try {
    const proposal = await call('careCopyReview', {
      id,
      grant,
      members,
      ...(additional.length ? { additional } : {}),
    });
    const ids = proposal.items.map((item) => item.id);
    if (pending.value !== id || proposal.items.length !== extras || !plan.add('copies', proposal, ids)) {
      if (proposal.plan) void call('careDismiss', { plan: proposal.plan }).catch(() => {});
      if (pending.value === id)
        message.value = 'Could not add these copies. Finish the current review or compare the files again.';
      return;
    }
    pending.value = '';
    plan.review();
  } catch {
    if (pending.value === id) message.value = 'Could not verify every copy. Keep the originals and check again.';
  } finally {
    if (pending.value === id) pending.value = '';
  }
}
function cancel() {
  clear();
  message.value = 'Comparison stopped. Your files are unchanged.';
}

watch([() => props.context.revision, () => props.context.folder?.grant, () => props.context.recursive, photos], clear, {
  flush: 'sync',
});
watch(
  () => props.context.visible,
  (shown) => {
    if (shown) return;
    if (pending.value) clear();
    else if (report.value?.similar.length || report.value?.similarVideos?.length) {
      report.value = { ...report.value, similar: [], similarVideos: [], compared: 0, videos: 0 };
      blurred.value = true;
      message.value = 'Previews cleared. Compare again to see them.';
    }
  },
  { flush: 'sync' },
);
onBeforeUnmount(clear);

async function compare() {
  const { folder, recursive, busy, visible } = props.context;
  if (!folder || !visible || busy || pending.value) return;
  clear();
  const id = crypto.randomUUID();
  pending.value = id;
  try {
    const result = await call('careDuplicates', { id, grant: folder.grant, recursive: !!recursive, photos: photos.value });
    if (pending.value === id) report.value = result;
  } catch {
    if (pending.value === id)
      message.value = 'Could not compare this folder. Choose a local folder outside cloud storage and managed photo libraries.';
  } finally {
    if (pending.value === id) pending.value = '';
  }
}

async function compareHome() {
  const { busy, visible } = props.context;
  if (!visible || busy || pending.value) return;
  clear();
  const id = crypto.randomUUID();
  pending.value = id;
  try {
    const result = await call('careHomeDuplicates', { id, photos: photos.value });
    if (pending.value === id) report.value = result;
  } catch {
    if (pending.value === id) message.value = 'Could not compare your allowed folders. Turn on folder access in Space first.';
  } finally {
    if (pending.value === id) pending.value = '';
  }
}
</script>

<template>
  <section class="care-card" data-testid="sc-duplicates" :aria-busy="!!pending">
    <div class="care-actions">
      <h3 class="grow">Duplicate files</h3>
      <button v-if="pending" type="button" class="btn" data-testid="sc-stop-duplicates" @click="cancel">Stop comparison</button>
      <button
        v-else-if="context.folder"
        type="button"
        class="btn"
        data-testid="sc-compare"
        :disabled="!context.visible || context.busy"
        @click="compare"
      >
        {{ report ? 'Compare again' : 'Compare file contents' }}
      </button>
      <button
        v-if="!pending && settings.careFolderChoice === true"
        type="button"
        class="btn"
        data-testid="sc-compare-home"
        :disabled="!context.visible || context.busy"
        @click="compareHome"
      >
        Check allowed folders
      </button>
    </div>
    <p class="hint">
      Reads matching-size files in this folder{{ context.recursive ? ' and its subfolders' : ' only' }}. Nothing is moved or
      removed. Use a local folder with downloaded files.
    </p>
    <label class="row"
      ><input type="checkbox" v-model="photos" :disabled="!!pending" data-testid="sc-photos" /> Also look for similar photos and
      videos</label
    >
    <p v-if="photos" class="hint">
      Creates temporary local previews of up to 256 JPEG, PNG, WebP or HEIC photos (up to 64 MiB each) and compares up to 48 local
      videos by five pictures of each. Nothing is preselected. Previews clear when you leave Storage.
    </p>
    <details>
      <summary>What gets checked?</summary>
      <p class="hint">
        Checks size, then a quick start-and-end sample, then full SHA-256 content. Skips empty files, dot names, links, detected
        cloud placeholders and managed libraries. Checks up to 100,000 entries, 24 levels, 16 GiB per file and 64 GiB of reads.
        Stops after about 120 seconds.
      </p>
    </details>
    <p v-if="pending || message" role="status" class="hint">{{ pending ? 'Comparing files locally…' : message }}</p>
    <template v-if="report && context.visible">
      <div class="care-actions">
        <strong class="grow" role="status">{{
          report.groups
            ? plural(report.groups, 'exact content match', 'exact content matches')
            : 'No exact matches found among the files checked.'
        }}</strong>
        <button type="button" class="btn" @click="clear">Clear results</button>
      </div>
      <p class="hint">
        {{ plural(report.files, 'eligible file') }} · {{ report.checked }} checked in full · {{ report.empty }} empty ·
        {{ report.linked }} repeated links
      </p>
      <p v-if="report.truncated || report.skipped || report.photoSkipped" class="care-note">
        Partial comparison. <span v-if="report.truncated">A scan limit was reached. </span>
        <span v-if="report.skipped">{{ plural(report.skipped, 'entry', 'entries') }} skipped or changed. </span>
        <span v-if="report.photoSkipped">{{ plural(report.photoSkipped, 'photo preview') }} unavailable or over the limit. </span>
        Other matches may exist.
      </p>
      <template v-if="report.exact.length">
        <p class="hint">
          Showing {{ report.exact.length }} of {{ report.groups }} groups. Each name shows its immediate folder where available.
          Tags, permissions, sidecars and project links can differ. Shared storage can reduce the space used.
        </p>
        <div class="care-actions">
          <input
            v-model="search"
            type="search"
            class="input grow"
            aria-label="Filter matching names"
            placeholder="Find a file or folder"
            autocomplete="off"
          />
          <select v-model="sort" class="select" aria-label="Sort exact matches">
            <option value="copies">Largest extra copies</option>
            <option value="size">Largest file</option>
            <option value="count">Most copies</option>
          </select>
        </div>
        <div class="care-actions">
          <AppIcon name="copy" :size="17" /><span class="num grow"
            >{{ bytes(copyTotal) }} in extra copies · {{ plural(exactGroups.length, 'visible group') }}</span
          >
          <span class="hint">Moving to Recovery frees no space. Final savings unknown.</span>
        </div>
        <p v-if="!exactGroups.length" class="hint">No listed names match this filter.</p>
        <details v-for="{ group, index, extra } in exactGroups" :key="index" class="match">
          <summary class="num">
            Group {{ index + 1 }} · {{ plural(group.count, 'file') }} ·
            <span :title="exact(group.bytes)">{{ bytes(group.bytes) }} each</span>
            <span class="hint"> · {{ bytes(extra) }} extra</span>
          </summary>
          <p v-if="group.bytes > 16 * 1024 ** 3" class="hint">
            These files exceed the 16 GiB move limit. Keep them here or review in your file manager.
          </p>
          <p v-if="group.suggestedKeeper != null && group.keepReason" class="hint">
            Suggested to keep: <strong>{{ group.members[group.suggestedKeeper]?.name }}</strong> · {{ group.keepReason }}
          </p>
          <p class="hint">One verified copy stays. Move reviewed copies to Trash when ready.</p>
          <ul class="care-list">
            <li v-for="(item, position) in group.members" :key="position">
              <bdi class="grow">{{ item.name }}</bdi><span class="hint"
                >In <bdi>{{ item.folder ?? 'selected folder' }}</bdi></span
              >
              <template v-if="plan && item.token">
                <label class="row"
                  ><input
                    type="radio"
                    :name="'keeper-' + context.tabId + '-' + index"
                    :aria-label="'Keep ' + item.name + ' in ' + (item.folder ?? 'selected folder')"
                    :checked="keep[index] === item.token"
                    :disabled="!!pending"
                    @change="chooseKeeper(index, item.token)"
                  />Keep</label
                >
                <label class="row"
                  ><input
                    type="checkbox"
                    :aria-label="'Move ' + item.name + ' to Safety Net'"
                    :checked="picks[index]?.includes(item.token) ?? false"
                    :disabled="!!pending || !keep[index] || keep[index] === item.token"
                    @change="mark(index, item.token)"
                  />Move</label
                >
              </template>
            </li>
          </ul>
          <div v-if="plan && group.members.filter((m) => m.token).length > 1" class="care-actions">
            <span class="hint grow">Choose which to keep, then select copies to move.</span>
            <span v-if="picks[index]?.length">{{ plural(picks[index]!.length, 'extra') }}</span>
          </div>
          <p v-else-if="plan" class="hint">Use the file picker for copies with indistinguishable labels or unsupported sizes.</p>
          <p v-if="group.count > group.members.length" class="hint">
            {{ group.count - group.members.length }} more names in this group.
          </p>
        </details>
        <div v-if="canReview" class="care-actions">
          <span class="hint grow" aria-live="polite"
            >{{ plural(count - choices.length, 'extra') }} · {{ plural(choices.length, 'keeper') }}.
            {{ count > 128 ? 'Choose up to 128 files including keepers.' : 'Filtering clears selections.' }}</span
          >
          <button
            type="button"
            class="btn primary"
            data-testid="sc-review-exact"
            :disabled="!context.visible || context.busy || !!pending || !count || count > 128"
            @click="review"
          >
            Review copies
          </button>
        </div>
        <div v-if="!canReview" class="care-actions">
          <button
            type="button"
            class="btn"
            data-testid="sc-copy-cleanup"
            :disabled="!context.visible || context.busy"
            @click="emit('request', { type: 'navigate', section: 'cleanup' })"
          >
            Open System Cleanup
          </button>
          <p class="hint grow">
            Choose Check copies there. Select the matching files together to verify them again and preview moving extras. Keep
            files needed in their current locations.
          </p>
        </div>
      </template>

      <template v-if="photos">
        <h4>Similar photos · {{ report.compared }} previews checked</h4>
        <p class="hint">
          Compares colour and transparency in a small grid against the first photo. One preview per exact match. Crops, edits,
          small text and motion may be missed. Keep originals and companion files together.
        </p>
        <div v-if="report.similar.length" class="care-actions">
          <label class="row">
            Maximum difference
            <input type="range" min="0" max="14" step="1" v-model.number="difference" />
            <span class="num">{{ difference }} of 255</span>
          </label>
          <label class="row"><input type="checkbox" v-model="blurred" />Blur previews</label>
        </div>
        <p v-if="!similar.length" class="hint" role="status">No similar previews found at this setting.</p>
        <div v-for="(group, index) in similar" :key="index" class="match">
          <div class="photos" :class="{ blurred }">
            <figure v-for="(photo, position) in group" :key="position">
              <img
                :src="photo.dataUrl"
                :alt="blurred ? 'Blurred preview' : 'Preview of ' + photo.file.name"
                width="128"
                height="128"
              />
              <figcaption>
                <strong>{{
                  position === 0
                    ? 'Reference'
                    : photo.shapes
                      ? 'Same shapes · turned, resized or recoloured'
                      : 'Difference ' + photo.difference + ' of 255'
                }}</strong>
                <bdi>{{ photo.file.name }}</bdi>
                <span v-if="photo.file.folder" class="hint"
                  >In <bdi>{{ photo.file.folder }}</bdi></span
                >
                <span class="num hint">{{ photo.width }} × {{ photo.height }} · {{ bytes(photo.bytes) }}</span>
              </figcaption>
            </figure>
          </div>
          <PhotoCompare v-if="!blurred" :group="group" />
        </div>
        <p v-if="report.videoSkipped" class="hint">
          {{ plural(report.videoSkipped, 'video') }} not compared. It was too short, too dark, too large or the time ran out.
        </p>
        <template v-if="report.similarVideos?.length">
          <h4>Similar videos · {{ report.similarVideos.length }} {{ report.similarVideos.length === 1 ? 'group' : 'groups' }}</h4>
          <p class="hint">Compared by sampled frames locally. Never preselected. Review carefully before removing any clip.</p>
          <div v-for="(vgroup, vidx) in report.similarVideos" :key="vidx" class="match">
            <div class="photos" :class="{ blurred }">
              <figure v-for="(vid, vpos) in vgroup" :key="vpos">
                <img
                  v-if="vid.dataUrl"
                  :src="vid.dataUrl"
                  :alt="blurred ? 'Blurred video frame' : 'Frame of ' + vid.file.name"
                  width="128"
                  height="128"
                />
                <figcaption>
                  <strong>{{ vpos === 0 ? 'Reference' : 'Frame difference ' + vid.difference }}</strong>
                  <bdi>{{ vid.file.name }}</bdi>
                  <span v-if="vid.file.folder" class="hint"
                    >In <bdi>{{ vid.file.folder }}</bdi></span
                  >
                  <span class="num hint">{{ bytes(vid.bytes) }}</span>
                </figcaption>
              </figure>
            </div>
          </div>
        </template>
      </template>
    </template>
  </section>
</template>

<style scoped>
summary {
  font-weight: 550;
}
details > p {
  margin-top: 8px;
}
.select {
  width: auto;
  max-width: 100%;
}
.match {
  border-top: 1px solid var(--line);
  padding-top: 10px;
}
.photos {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(150px, 100%), 1fr));
  gap: 12px;
}
figure {
  margin: 0;
  min-width: 0;
  overflow: hidden;
}
img {
  display: block;
  max-width: 100%;
  object-fit: contain;
  background: var(--sunken);
  border-radius: var(--r);
}
.blurred img {
  filter: blur(10px);
}
figcaption {
  display: grid;
  gap: 3px;
  margin-top: 8px;
  font-size: 13px;
}
label.row {
  flex-wrap: wrap;
}
</style>
