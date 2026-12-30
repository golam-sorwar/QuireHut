<script setup>
import { computed, ref } from 'vue'
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href } from './nav.js'
import {
  CURRENT_RELEASE,
  UPCOMING_VERSION,
  categories,
  features,
  fileTypes,
  platformFilters,
  upcomingFeatures
} from './catalog.js'

const query = ref('')
const category = ref('all')
const fileType = ref('all')
const platform = ref('all')

const hasFilters = computed(() =>
  Boolean(query.value.trim() || category.value !== 'all' || fileType.value !== 'all' || platform.value !== 'all')
)

const filtered = computed(() => {
  const words = query.value.trim().toLowerCase().split(/\s+/).filter(Boolean)
  return features.filter(item => {
    if (category.value !== 'all' && item.category !== category.value) return false
    if (fileType.value !== 'all' && !item.fileTypes.includes(fileType.value)) return false
    if (platform.value !== 'all' && !item.platforms.includes(platform.value)) return false
    if (!words.length) return true
    const hay = [item.name, item.summary, item.path, item.exception, ...item.aliases].join(' ').toLowerCase()
    return words.every(word => hay.includes(word))
  })
})

const platformLabel = { windows: 'Windows', macos: 'macOS', linux: 'Linux' }

function reset() {
  query.value = ''
  category.value = 'all'
  fileType.value = 'all'
  platform.value = 'all'
}
</script>

<template>
  <section class="q-explorer" aria-labelledby="feature-catalogue-heading">
    <div class="q-explorer-head">
      <div>
        <h2 id="feature-catalogue-heading" class="q-explorer-title">Explore features in {{ CURRENT_RELEASE }}</h2>
        <p class="q-explorer-sub">Filter what is available in today’s download by task, file type or operating system.</p>
      </div>
      <span class="q-release-pill">Included in {{ CURRENT_RELEASE }}</span>
    </div>

    <div class="q-explorer-controls">
      <label class="q-field q-field-search">
        <span class="q-field-label">Search features</span>
        <span class="q-input-wrap">
          <Icon name="search" :size="18" />
          <input
            v-model="query"
            type="search"
            placeholder="Try “500 KB”, “Data Studio”, “scan”, “video”…"
            autocomplete="off"
          >
        </span>
      </label>

      <label class="q-field">
        <span class="q-field-label">File type</span>
        <select v-model="fileType">
          <option v-for="item in fileTypes" :key="item.id" :value="item.id">{{ item.label }}</option>
        </select>
      </label>

      <label class="q-field">
        <span class="q-field-label">Platform</span>
        <select v-model="platform">
          <option v-for="item in platformFilters" :key="item.id" :value="item.id">{{ item.label }}</option>
        </select>
      </label>
    </div>

    <div class="q-cat-bar" role="group" aria-label="Filter by category">
      <button
        v-for="cat in categories"
        :key="cat.id"
        type="button"
        class="q-cat-btn"
        :aria-pressed="category === cat.id"
        @click="category = cat.id"
      >{{ cat.label }}</button>
    </div>

    <div class="q-explorer-bar">
      <p class="q-explorer-count" role="status" aria-live="polite">
        Showing <strong>{{ filtered.length }}</strong> of {{ features.length }} feature groups in {{ CURRENT_RELEASE }}
      </p>
      <button v-if="hasFilters" type="button" class="q-reset-btn" @click="reset">Reset filters</button>
    </div>

    <div v-if="!filtered.length" class="q-explorer-empty">
      <Icon name="search" :size="26" />
      <strong>No matching features in {{ CURRENT_RELEASE }}</strong>
      <p>Try broader words, clear a platform or file filter, or check the <a :href="withBase('/help.html')">user manual</a>.</p>
      <button type="button" class="q-reset-btn" @click="reset">Show all features</button>
    </div>

    <ul v-else class="q-feature-grid">
      <li v-for="item in filtered" :key="item.id" class="q-feature-card">
        <div class="q-feature-top">
          <span class="q-chip"><Icon :name="item.icon" :size="19" /></span>
          <div class="q-feature-heading">
            <h3>{{ item.name }}</h3>
            <p class="q-feature-path">{{ item.path }}</p>
          </div>
        </div>
        <p class="q-feature-summary">{{ item.summary }}</p>
        <p class="q-feature-note"><strong>Note:</strong> {{ item.exception }}</p>
        <div class="q-feature-foot">
          <ul class="q-os-tags" aria-label="Supported systems">
            <li v-for="os in item.platforms" :key="os">{{ platformLabel[os] }}</li>
          </ul>
          <a class="q-feature-link" :href="withBase(href(item.link))">
            Open guide
            <Icon name="arrow" :size="15" />
          </a>
        </div>
      </li>
    </ul>

    <details class="q-upcoming-box">
      <summary>
        <span>
          <strong>In development for version {{ UPCOMING_VERSION }}</strong>
          <small>Not included in the {{ CURRENT_RELEASE }} installers yet ({{ upcomingFeatures.length }} studio previews)</small>
        </span>
        <Icon name="chevron" :size="18" />
      </summary>
      <ul class="q-upcoming-list">
        <li v-for="item in upcomingFeatures" :key="item.id">
          <span class="q-chip"><Icon :name="item.icon" :size="18" /></span>
          <div>
            <strong>{{ item.name }} <span class="q-upcoming-tag">Upcoming {{ UPCOMING_VERSION }}</span></strong>
            <p>{{ item.summary }}</p>
            <a :href="withBase(href(item.link))">Read preview documentation</a>
          </div>
        </li>
      </ul>
    </details>
  </section>
</template>

<style scoped>
.q-explorer {
  margin: 22px 0 28px;
  padding: 20px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 20px;
  background: var(--vp-c-bg-soft);
}
.q-explorer-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px 16px;
  margin-bottom: 16px;
}
.q-explorer-title {
  margin: 0 !important;
  padding: 0 !important;
  border: 0 !important;
  font-size: 21px !important;
  line-height: 1.25 !important;
  letter-spacing: -0.02em;
  color: var(--vp-c-text-1);
}
.q-explorer-sub {
  margin: 4px 0 0 !important;
  font-size: 14px;
  color: var(--vp-c-text-2);
}
.q-release-pill {
  display: inline-flex;
  align-items: center;
  padding: 4px 12px;
  border-radius: 999px;
  background: var(--vp-c-brand-3);
  color: #fff;
  font-size: 12.5px;
  font-weight: 700;
  white-space: nowrap;
}
.dark .q-release-pill {
  background: var(--q-mint);
  color: var(--q-ink);
}
.q-explorer-controls {
  display: grid;
  grid-template-columns: minmax(0, 1.8fr) repeat(2, minmax(0, 1fr));
  gap: 10px;
  margin-bottom: 12px;
}
.q-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}
.q-field-label {
  font-size: 12.5px;
  font-weight: 650;
  color: var(--vp-c-text-2);
}
.q-input-wrap {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 44px;
  padding: 0 12px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-2);
}
.q-input-wrap:focus-within {
  border-color: var(--vp-c-brand-1);
  box-shadow: 0 0 0 2px var(--vp-c-brand-soft);
}
.q-input-wrap input {
  flex: 1;
  min-width: 0;
  height: 42px;
  border: 0;
  background: transparent;
  color: var(--vp-c-text-1);
  font: inherit;
  font-size: 14.5px;
  outline: none;
}
.q-field select {
  min-height: 44px;
  padding: 0 12px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font: inherit;
  font-size: 14.5px;
}
.q-field select:focus-visible {
  outline: 2px solid var(--vp-c-brand-1);
  outline-offset: 2px;
}
.q-cat-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-bottom: 14px;
}
.q-cat-btn {
  min-height: 36px;
  padding: 0 13px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 999px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-2);
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}
.q-cat-btn:hover {
  border-color: var(--vp-c-brand-1);
  color: var(--vp-c-text-1);
}
.q-cat-btn[aria-pressed='true'] {
  border-color: var(--vp-c-brand-3);
  background: var(--vp-c-brand-3);
  color: #fff;
}
.dark .q-cat-btn[aria-pressed='true'] {
  border-color: var(--q-mint);
  background: var(--q-mint);
  color: var(--q-ink);
}
.q-explorer-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 14px;
}
.q-explorer-count {
  margin: 0 !important;
  font-size: 13.5px;
  color: var(--vp-c-text-2);
}
.q-reset-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 36px;
  padding: 0 14px;
  border: 1px solid var(--vp-c-brand-1);
  border-radius: 999px;
  background: var(--vp-c-bg);
  color: var(--vp-c-brand-1);
  font-size: 13px;
  font-weight: 650;
  cursor: pointer;
}
.q-reset-btn:hover {
  background: var(--vp-c-brand-soft);
}
.q-explorer-empty {
  display: grid;
  justify-items: center;
  gap: 8px;
  padding: 28px 16px;
  border: 1px dashed var(--vp-c-divider);
  border-radius: 14px;
  background: var(--vp-c-bg);
  text-align: center;
  color: var(--vp-c-text-2);
}
.q-explorer-empty strong {
  color: var(--vp-c-text-1);
  font-size: 16px;
}
.q-explorer-empty p {
  margin: 0 !important;
  font-size: 14px;
}
.q-feature-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  margin: 0 !important;
  padding: 0 !important;
  list-style: none !important;
}
.q-feature-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin: 0 !important;
  padding: 16px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 16px;
  background: var(--vp-c-bg);
}
.q-feature-top {
  display: flex;
  align-items: flex-start;
  gap: 12px;
}
.q-feature-heading {
  min-width: 0;
}
.q-feature-heading h3 {
  margin: 0 !important;
  font-size: 15.5px !important;
  font-weight: 700;
  line-height: 1.3;
  color: var(--vp-c-text-1);
}
.q-feature-path {
  margin: 2px 0 0 !important;
  font-size: 12.5px;
  line-height: 1.4;
  color: var(--vp-c-brand-1);
  font-weight: 600;
}
.q-feature-summary {
  margin: 0 !important;
  font-size: 13.5px;
  line-height: 1.55;
  color: var(--vp-c-text-1);
}
.q-feature-note {
  margin: 0 !important;
  padding: 8px 10px;
  border-radius: 10px;
  background: var(--vp-c-bg-soft);
  font-size: 12.5px;
  line-height: 1.45;
  color: var(--vp-c-text-2);
}
.q-feature-foot {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: auto;
  padding-top: 6px;
  border-top: 1px solid var(--vp-c-divider);
}
.q-os-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  margin: 0 !important;
  padding: 0 !important;
  list-style: none !important;
}
.q-os-tags li {
  margin: 0 !important;
  padding: 2px 8px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 999px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--vp-c-text-2);
  background: var(--vp-c-bg-soft);
}
.q-feature-link {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-height: 36px;
  font-size: 13.5px;
  font-weight: 650;
  color: var(--vp-c-brand-1);
  text-decoration: none;
}
.q-feature-link:hover {
  text-decoration: underline;
  text-underline-offset: 3px;
}

.q-upcoming-box {
  margin-top: 16px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 16px;
  background: var(--vp-c-bg);
  overflow: hidden;
}
.q-upcoming-box summary {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 52px;
  padding: 12px 16px;
  cursor: pointer;
  list-style: none;
}
.q-upcoming-box summary::-webkit-details-marker {
  display: none;
}
.q-upcoming-box summary strong {
  display: block;
  font-size: 14.5px;
  color: var(--vp-c-text-1);
}
.q-upcoming-box summary small {
  display: block;
  font-size: 12.5px;
  color: var(--vp-c-text-2);
}
.q-upcoming-box[open] summary svg {
  transform: rotate(180deg);
}
.q-upcoming-list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
  margin: 0 !important;
  padding: 0 16px 16px !important;
  list-style: none !important;
}
.q-upcoming-list li {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  margin: 0 !important;
  padding: 12px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-c-bg-soft);
}
.q-upcoming-list strong {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  font-size: 14px;
  color: var(--vp-c-text-1);
}
.q-upcoming-tag {
  padding: 1px 7px;
  border-radius: 999px;
  border: 1px solid color-mix(in srgb, var(--q-amber) 50%, var(--vp-c-divider));
  background: color-mix(in srgb, var(--q-amber) 14%, var(--vp-c-bg));
  color: var(--q-amber-deep);
  font-size: 11px;
  font-weight: 700;
}
.q-upcoming-list p {
  margin: 4px 0 6px !important;
  font-size: 13px;
  line-height: 1.5;
  color: var(--vp-c-text-2);
}
.q-upcoming-list a {
  font-size: 13px;
  font-weight: 600;
}

@media (max-width: 767px) {
  .q-explorer {
    padding: 14px;
  }
  .q-explorer-controls,
  .q-feature-grid,
  .q-upcoming-list {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
