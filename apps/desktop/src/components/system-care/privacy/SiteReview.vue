<script setup lang="ts">
import { computed, reactive, ref } from 'vue';
import AppIcon from '@/components/AppIcon.vue';
import { browserGuide, compareSiteScope, ownerFields, targetFields, type SiteChoices } from '@/lib/system-care/privacy/model';

const unchecked = { boundary: '', hosts: '', category: '', range: '', sync: '', drafts: '' } as const;
const initial = { browser: '', profile: '', location: '', container: '', problem: '', period: '', ...unchecked } as const;
const choice = reactive<SiteChoices>({ ...initial });
const keepSignIn = ref(false);
const review = computed(() => compareSiteScope(choice, keepSignIn.value));
const count = computed(() => Object.values(choice).filter(Boolean).length);
const ready = computed(() => (Object.keys(targetFields) as (keyof typeof targetFields)[]).every((key) => choice[key]));
const total = Object.keys(initial).length;

function resetCoverage() {
  Object.assign(choice, unchecked);
}
function clear() {
  Object.assign(choice, initial);
  keepSignIn.value = false;
}
</script>

<template>
  <div class="care-actions">
    <span class="hint grow">One site · No address needed · No changes made</span>
    <button class="btn quiet" type="button" :disabled="!count && !keepSignIn" @click="clear">
      <AppIcon name="retry" :size="16" />Start over
    </button>
  </div>
  <div class="care-grid">
    <section class="care-card">
      <div class="care-actions">
        <span class="step"><AppIcon name="sliders" :size="18" /></span>
        <h3 class="grow">What do you need?</h3>
      </div>
      <div class="fields">
        <label v-for="(field, key) in targetFields" :key="key" class="field">
          <span class="label">{{ field.label }}</span>
          <select
            v-model="choice[key]"
            class="select"
            autocomplete="off"
            :data-testid="'sc-privacy-' + key"
            @change="resetCoverage"
          >
            <option value="">Choose…</option>
            <option v-for="(label, value) in field.choices" :key="value" :value="value">{{ label }}</option>
          </select>
        </label>
      </div>
      <label class="check">
        <input v-model="keepSignIn" type="checkbox" data-testid="sc-site-keep" @change="resetCoverage" />
        I need to stay signed in
      </label>
      <p class="hint">{{ review.suggestion }}</p>
    </section>
    <section class="care-card">
      <div class="care-actions">
        <span class="step"><AppIcon name="compare" :size="18" /></span>
        <h3>Compare with {{ review.owner }}</h3>
      </div>
      <template v-if="ready">
        <div class="fields">
          <label v-for="(field, key) in ownerFields" :key="key" class="field">
            <span class="label">{{ field.label }}</span>
            <select v-model="choice[key]" class="select" autocomplete="off" :data-testid="'sc-privacy-' + key">
              <option value="">Not checked</option>
              <option v-for="(label, value) in field.choices" :key="value" :value="value">{{ label }}</option>
            </select>
          </label>
        </div>
        <p class="hint">Only my selection means this window, profile and container. Leave unknowns unchecked.</p>
      </template>
      <div v-else class="summary">
        <AppIcon name="shield" :size="29" />
        <p>Choose your browser and scope first.</p>
      </div>
      <p class="care-note"><AppIcon name="info" :size="16" />{{ browserGuide(choice) }}</p>
    </section>
  </div>
  <section
    class="decision"
    :class="{ blocked: review.blocked && (count === total || review.reasons.length > 1) }"
    role="status"
    data-testid="sc-privacy-decision"
  >
    <div class="care-actions">
      <AppIcon :name="review.blocked ? 'shield' : 'check'" :size="19" />
      <h3 class="grow">{{ review.blocked ? 'Stop before resetting' : 'Your choices match' }}</h3>
      <span>{{ count }} of {{ total }} checked</span>
    </div>
    <div class="progress" aria-hidden="true"><span :style="{ width: (count / total) * 100 + '%' }" /></div>
    <ul v-if="review.blocked">
      <li v-for="reason in review.reasons" :key="reason">{{ reason }}</li>
    </ul>
    <p v-else>Check the final scope in {{ review.owner }}. Only you can verify that the site and other sign-ins still work.</p>
    <dl v-if="ready" class="scope">
      <div>
        <dt>Browser and profile</dt>
        <dd>{{ review.owner }} · {{ choice.profile && targetFields.profile.choices[choice.profile] }}</dd>
      </div>
      <div>
        <dt>Removal and time</dt>
        <dd>
          {{ choice.category ? ownerFields.category.choices[choice.category] : 'Not checked' }} ·
          {{ choice.range ? ownerFields.range.choices[choice.range] : 'Not checked' }}
        </dd>
      </div>
      <div>
        <dt>Other devices</dt>
        <dd>{{ choice.sync ? ownerFields.sync.choices[choice.sync] : 'Not checked' }}</dd>
      </div>
    </dl>
    <p v-if="ready" class="hint">
      Use the browser’s own controls for cookies, sign-ins and browsing history. Review what will be lost there before confirming.
    </p>
    <p class="hint">Based on your answers only. QuireHut hasn’t inspected browser or account data.</p>
  </section>
</template>
<style scoped>
.scope {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr));
  gap: 8px;
  margin: 0;
}
.scope dt {
  font-size: 12px;
  color: var(--muted);
}
.scope dd {
  margin: 3px 0 0;
}
.fields {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(144px, 100%), 1fr));
  gap: 10px;
}
.select {
  min-width: 0;
  width: 100%;
  font-size: 13px;
  text-overflow: ellipsis;
}
.step {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  color: var(--action);
  background: var(--tint);
  border-radius: var(--r);
}
.summary {
  display: grid;
  gap: 12px;
  justify-items: center;
  text-align: center;
  padding: 24px;
  color: var(--muted);
}
.summary svg {
  color: var(--action);
}
.decision {
  display: grid;
  gap: 10px;
  padding: 15px 18px;
  border-radius: var(--r-l);
  background: var(--tint);
  color: var(--tint-ink);
  font-size: 14px;
}
.blocked {
  background: var(--warn-tint);
  color: var(--warn);
}
.progress {
  height: 5px;
  border-radius: 5px;
  overflow: hidden;
  background: color-mix(in srgb, currentColor 10%, transparent);
}
.progress span {
  display: block;
  height: 100%;
  background: var(--action);
}
.blocked .progress span {
  background: var(--warn);
}
ul {
  list-style: disc;
  padding-left: 18px;
}
</style>
