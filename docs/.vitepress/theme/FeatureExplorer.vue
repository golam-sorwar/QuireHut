<script setup>
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href } from './nav.js'
import { CURRENT_RELEASE, capabilities, categories, isInRelease, platformFilters } from './catalog.js'
import { searchCatalog } from './featureSearch.js'

const STORAGE_KEY = 'quirehut-features-state'
const SCROLL_KEY = 'quirehut-features-scroll'
const DEFAULT_LIMIT = 8

const query = ref('')
const category = ref('all')
const platform = ref('all')
const releaseOnly = ref(false)
const showAll = ref(false)
let hydrated = false
// Only useful while something on this page is not in the download yet.
const someUnreleased = capabilities.some(item => !isInRelease(item.minVersion))

const results = computed(() =>
  searchCatalog({
    query: query.value,
    category: category.value,
    platform: platform.value,
    releaseOnly: releaseOnly.value
  })
)

const hasFilters = computed(() =>
  Boolean(query.value.trim() || category.value !== 'all' || platform.value !== 'all' || releaseOnly.value)
)

const visibleSupported = computed(() => {
  if (hasFilters.value || showAll.value) return results.value.supported
  return results.value.supported.slice(0, DEFAULT_LIMIT)
})

const hiddenCount = computed(() =>
  Math.max(0, results.value.supported.length - visibleSupported.value.length)
)

const platformLabel = { windows: 'Windows', macos: 'macOS', linux: 'Linux' }
// Naming the systems one by one only helps when they differ.
const everywhere = item => Object.keys(platformLabel).every(os => item.platforms[os] === 'supported')
const statusLabel = {
  supported: '',
  optional: 'Optional setup',
  experimental: 'Not tried on a real computer yet'
}

function readStateFromUrlOrStorage() {
  if (typeof window === 'undefined') return
  const params = new URLSearchParams(window.location.search)
  const hasParams = params.has('q') || params.has('cat') || params.has('os') || params.has('rel')
  if (hasParams) {
    query.value = params.get('q') || ''
    category.value = categories.some(c => c.id === params.get('cat')) ? params.get('cat') : 'all'
    platform.value = platformFilters.some(p => p.id === params.get('os')) ? params.get('os') : 'all'
    releaseOnly.value = someUnreleased && params.get('rel') === '1'
    return
  }
  try {
    const saved = JSON.parse(sessionStorage.getItem(STORAGE_KEY) || 'null')
    if (saved && typeof saved === 'object') {
      query.value = typeof saved.q === 'string' ? saved.q : ''
      category.value = categories.some(c => c.id === saved.cat) ? saved.cat : 'all'
      platform.value = platformFilters.some(p => p.id === saved.os) ? saved.os : 'all'
      releaseOnly.value = someUnreleased && Boolean(saved.rel)
      showAll.value = Boolean(saved.showAll)
    }
  } catch {
    // Ignore storage errors in private browsing.
  }
}

function syncState() {
  if (!hydrated || typeof window === 'undefined') return
  const url = new URL(window.location.href)
  if (query.value.trim()) url.searchParams.set('q', query.value.trim())
  else url.searchParams.delete('q')
  if (category.value !== 'all') url.searchParams.set('cat', category.value)
  else url.searchParams.delete('cat')
  if (platform.value !== 'all') url.searchParams.set('os', platform.value)
  else url.searchParams.delete('os')
  if (releaseOnly.value) url.searchParams.set('rel', '1')
  else url.searchParams.delete('rel')
  window.history.replaceState(window.history.state, '', url.pathname + url.search + url.hash)
  try {
    sessionStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({ q: query.value, cat: category.value, os: platform.value, rel: releaseOnly.value, showAll: showAll.value })
    )
  } catch {
    // Ignore storage errors.
  }
}

function saveScroll() {
  try {
    sessionStorage.setItem(SCROLL_KEY, String(Math.round(window.scrollY)))
  } catch {
    // Ignore storage errors.
  }
}

function reset() {
  query.value = ''
  category.value = 'all'
  platform.value = 'all'
  releaseOnly.value = false
  showAll.value = false
}

watch([query, category, platform, releaseOnly, showAll], syncState)

function onPopState() {
  readStateFromUrlOrStorage()
}

onMounted(() => {
  readStateFromUrlOrStorage()
  hydrated = true
  syncState()
  window.addEventListener('popstate', onPopState)
  // Restore scroll when returning from a guide without a hash target.
  if (!window.location.hash) {
    try {
      const y = Number(sessionStorage.getItem(SCROLL_KEY) || 0)
      if (y > 0) {
        sessionStorage.removeItem(SCROLL_KEY)
        requestAnimationFrame(() => window.scrollTo({ top: y }))
      }
    } catch {
      // Ignore storage errors.
    }
  }
})

onUnmounted(() => {
  window.removeEventListener('popstate', onPopState)
})
</script>

<template>
  <section class="q-explorer" aria-label="Feature finder">
    <div class="q-explorer-top">
      <div class="q-search-row-box">
        <label class="visually-hidden" for="qh-feature-search">Search features</label>
        <span class="q-input-wrap">
          <Icon name="search" :size="18" />
          <input
            id="qh-feature-search"
            v-model="query"
            type="search"
            placeholder="Try “sign a PDF”"
            enterkeyhint="search"
            autocomplete="off"
          >
          <button
            v-if="query"
            type="button"
            class="q-clear-input"
            aria-label="Clear feature search"
            @click="query = ''"
          >
            <Icon name="close" :size="16" />
          </button>
        </span>
      </div>

      <div class="q-filter-row">
        <div class="q-os-pills" role="group" aria-label="Filter by operating system">
          <button
            v-for="item in platformFilters"
            :key="item.id"
            type="button"
            class="q-pill-btn"
            :aria-pressed="platform === item.id"
            :aria-label="item.id === 'all' ? 'All systems' : undefined"
            @click="platform = item.id"
          >{{ item.label }}</button>
        </div>

        <label class="q-cat-select-wrap">
          <span class="visually-hidden">Category</span>
          <select v-model="category" aria-label="Filter by category">
            <option v-for="cat in categories" :key="cat.id" :value="cat.id">{{ cat.label }}</option>
          </select>
          <Icon name="chevron" :size="14" />
        </label>

        <button
          v-if="someUnreleased"
          type="button"
          class="q-pill-btn q-release-toggle"
          :aria-pressed="releaseOnly"
          @click="releaseOnly = !releaseOnly"
        >In {{ CURRENT_RELEASE }} download</button>
      </div>
    </div>

    <div class="q-explorer-bar">
      <p class="q-explorer-count" role="status" aria-live="polite">
        <template v-if="results.supported.length">
          <strong>{{ results.supported.length }}</strong>
          {{ results.supported.length === 1 ? 'result' : 'results' }}
          <template v-if="releaseOnly">in {{ CURRENT_RELEASE }}</template>
          <template v-if="platform !== 'all'"> for {{ platformLabel[platform] }}</template>
        </template>
        <template v-else>
          Nothing found<template v-if="results.query"> for “{{ results.query }}”</template><template v-if="platform !== 'all'"> on {{ platformLabel[platform] }}</template><template v-if="releaseOnly"> in {{ CURRENT_RELEASE }}</template>
        </template>
      </p>
      <button v-if="hasFilters" type="button" class="q-reset-btn" @click="reset">Reset filters</button>
    </div>

    <!-- Honest unsupported explanations (e.g. 7z, Camera RAW, handwriting) -->
    <div v-if="results.unsupportedNotices.length" class="q-notice-stack" role="region" aria-label="Unsupported features">
      <div v-for="notice in results.unsupportedNotices" :key="notice.id" class="q-status-card is-warn">
        <div>
          <span class="qh-pill qh-pill-upcoming">Not supported yet</span>
          <strong>{{ notice.title }}</strong>
          <p>{{ notice.message }}</p>
        </div>
        <a :href="withBase(href(notice.link))" @click="saveScroll">{{ notice.linkLabel }} →</a>
      </div>
    </div>

    <!-- Platform-unavailable notices (e.g. computer sound on macOS, direct scanner on Windows) -->
    <div v-if="results.unavailableForPlatform.length" class="q-notice-stack" role="region" aria-label="Unavailable on selected platform">
      <div v-for="item in results.unavailableForPlatform" :key="item.id" class="q-status-card is-warn">
        <div>
          <span class="qh-pill qh-pill-upcoming">Not available on {{ platformLabel[platform] }}</span>
          <strong>{{ item.name }}</strong>
          <p>{{ item.platformReason }}</p>
        </div>
        <a :href="withBase(href(item.link))" @click="saveScroll">See platform details →</a>
      </div>
    </div>

    <!-- What was found. The whole card opens the guide, with one link for the keyboard. -->
    <ul v-if="visibleSupported.length" class="q-feature-grid">
      <li v-for="item in visibleSupported" :key="item.id" class="q-feature-card">
        <div class="q-feature-head">
          <span class="q-chip"><Icon :name="item.icon" :size="18" /></span>
          <div class="q-feature-title-wrap">
            <h3><a :href="withBase(href(item.link))" @click="saveScroll">{{ item.name }}</a></h3>
            <p class="q-feature-path"><template v-if="item.matchedTool && item.matchedTool !== item.name">Tool: {{ item.matchedTool }}</template><template v-else>{{ item.path }}</template></p>
          </div>
          <span v-if="item.requiresVersion" class="qh-pill qh-pill-upcoming">Not in the download yet</span>
        </div>

        <p class="q-feature-summary">{{ item.summary }}</p>

        <p class="q-feature-meta-line">
          <span>{{ item.inputsOutputs }}</span>
          <template v-if="item.offlineNote !== '100% offline'"><span>{{ item.offlineNote }}</span></template>
        </p>

        <p v-if="platform !== 'all' && item.platformNotes?.[platform]" class="q-feature-note">
          <strong>{{ platformLabel[platform] }}:</strong> {{ item.platformNotes[platform] }}
        </p>
        <p v-else class="q-feature-note">
          <strong>Good to know:</strong> {{ item.limitation }}
        </p>

        <div class="q-feature-foot">
          <p v-if="everywhere(item)" class="q-os-all">Windows, macOS and Linux</p>
          <ul v-else class="q-os-tags" aria-label="Supported systems">
            <li
              v-for="os in ['windows', 'macos', 'linux']"
              :key="os"
              :class="{ unavailable: item.platforms[os] === 'unavailable' }"
            >
              {{ platformLabel[os] }}<template v-if="item.platforms[os] === 'unavailable'"> (not available)</template><template v-else-if="statusLabel[item.platforms[os]]"> · {{ statusLabel[item.platforms[os]] }}</template>
            </li>
          </ul>
          <span class="q-feature-link" aria-hidden="true">Open guide<Icon name="arrow" :size="15" /></span>
        </div>
      </li>
    </ul>

    <div v-if="hiddenCount > 0" class="q-more-wrap">
      <button type="button" class="qh-btn qh-btn-secondary" @click="showAll = true">
        Show all {{ results.supported.length }} features
      </button>
    </div>

    <!-- Shown when "In current download" filter hides an implemented next-release capability -->
    <div v-if="results.query && results.upcomingMatches.length" class="q-notice-stack" role="region" aria-label="Requires newer release">
      <div v-for="item in results.upcomingMatches" :key="item.id" class="q-status-card is-upcoming">
        <div>
          <span class="qh-pill qh-pill-upcoming">Comes with {{ item.requiresVersion }} · The download is {{ CURRENT_RELEASE }}</span>
          <strong>{{ item.name }}</strong>
          <p>{{ item.summary }}</p>
        </div>
        <a :href="withBase(href(item.link))" @click="saveScroll">Open guide →</a>
      </div>
    </div>

    <!-- Empty state when nothing matched at all -->
    <div
      v-if="!results.supported.length && !results.unsupportedNotices.length && !results.unavailableForPlatform.length && !(results.query && results.upcomingMatches.length)"
      class="q-explorer-empty"
    >
      <Icon name="search" :size="24" />
      <strong>Nothing found for “{{ results.query }}”</strong>
      <p>Try simpler words, reset filters, or check <a :href="withBase('/limitations.html')">what QuireHut can’t do yet</a>.</p>
      <button type="button" class="q-reset-btn" @click="reset">Show all features</button>
    </div>
  </section>
</template>

<style scoped>
.q-explorer {
  margin: 12px 0 28px;
}
.q-explorer-top {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  padding: 14px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-surface);
}
.q-search-row-box,
.q-filter-row {
  min-width: 0;
}
.q-input-wrap {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  min-width: 0;
  min-height: 46px;
  padding: 0 6px 0 12px;
  border: 1px solid var(--qh-border-strong);
  border-radius: var(--qh-radius-md);
  background: var(--qh-bg);
  color: var(--qh-ink-muted);
}
.q-input-wrap:focus-within {
  border-color: var(--qh-accent);
  box-shadow: 0 0 0 2px var(--qh-accent-soft);
}
.q-input-wrap input {
  flex: 1 1 0;
  width: 100%;
  min-width: 0;
  height: 44px;
  border: 0;
  background: transparent;
  color: var(--qh-ink);
  font: inherit;
  font-size: 16px;
  outline: none;
  -webkit-appearance: none;
  appearance: none;
}
.q-input-wrap input::-webkit-search-cancel-button,
.q-input-wrap input::-webkit-search-decoration {
  -webkit-appearance: none;
  appearance: none;
  display: none;
}
.q-clear-input {
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  border-radius: var(--qh-radius-sm);
  color: var(--qh-ink-muted);
  cursor: pointer;
}
.q-clear-input:hover {
  color: var(--qh-ink);
  background: var(--qh-surface);
}
.q-filter-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.q-os-pills {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.q-pill-btn {
  min-height: 44px;
  padding: 0 14px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-pill);
  background: var(--qh-bg);
  color: var(--qh-ink-muted);
  font-size: 13.5px;
  font-weight: 600;
  cursor: pointer;
}
.q-pill-btn:hover {
  border-color: var(--qh-accent);
  color: var(--qh-ink);
}
.q-pill-btn[aria-pressed='true'] {
  border-color: var(--qh-accent);
  background: var(--qh-accent);
  color: var(--qh-accent-ink);
}
.q-cat-select-wrap {
  position: relative;
  flex: 1 1 180px;
  max-width: 260px;
}
.q-cat-select-wrap select {
  width: 100%;
  min-height: 44px;
  padding: 0 12px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-md);
  background: var(--qh-bg);
  color: var(--qh-ink);
  font: inherit;
  font-size: 15px;
  cursor: pointer;
}
.q-cat-select-wrap svg {
  position: absolute;
  top: 15px;
  right: 14px;
  pointer-events: none;
  color: var(--qh-ink-muted);
}

.q-explorer-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin: 12px 2px;
}
.q-explorer-count {
  margin: 0 !important;
  font-size: 13.5px;
  color: var(--qh-ink-muted);
}
.q-reset-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 44px;
  padding: 0 14px;
  border: 1px solid var(--qh-accent);
  border-radius: var(--qh-radius-pill);
  background: var(--qh-bg);
  color: var(--qh-accent);
  font-size: 13px;
  font-weight: 650;
  cursor: pointer;
}
.q-reset-btn:hover {
  background: var(--qh-accent-soft);
}

.q-notice-stack {
  display: grid;
  gap: 10px;
  margin-bottom: 14px;
}
.q-status-card {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px 16px;
  padding: 14px 16px;
  border-radius: var(--qh-radius-md);
  border: 1px solid var(--qh-amber-border);
  border-left: 4px solid var(--q-amber);
  background: var(--qh-amber-bg);
}
.q-status-card strong {
  display: block;
  margin-top: 4px;
  font-size: 15px;
  color: var(--qh-ink);
}
.q-status-card p {
  margin: 4px 0 0 !important;
  font-size: 13.5px;
  line-height: 1.5;
  color: var(--qh-ink-muted);
}
.q-status-card a {
  font-size: 13.5px;
  font-weight: 650;
  white-space: nowrap;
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
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin: 0 !important;
  padding: 15px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-bg);
  transition: border-color .15s, box-shadow .15s;
}
.q-feature-card:hover {
  border-color: var(--qh-accent);
  box-shadow: var(--qh-shadow-md);
}
.q-feature-card h3 a {
  color: inherit;
  font-weight: 700;
  text-decoration: none;
}
.q-feature-card h3 a::after {
  content: '';
  position: absolute;
  inset: 0;
  border-radius: var(--qh-radius-lg);
}
.q-feature-card h3 a:focus-visible {
  outline: none;
}
.q-feature-card:has(h3 a:focus-visible) {
  outline: 3px solid var(--vp-c-brand-2);
  outline-offset: 2px;
}
.q-feature-head {
  display: flex;
  align-items: flex-start;
  gap: 10px;
}
.q-feature-title-wrap {
  flex: 1;
  min-width: 0;
}
.q-feature-title-wrap h3 {
  margin: 0 !important;
  font-size: 15.5px !important;
  font-weight: 700;
  line-height: 1.3;
  color: var(--qh-ink);
}
.q-feature-path {
  margin: 2px 0 0 !important;
  font-size: 12.5px;
  line-height: 1.35;
  color: var(--qh-accent);
  font-weight: 600;
}
.q-feature-summary {
  margin: 0 !important;
  font-size: 13.5px;
  line-height: 1.5;
  color: var(--qh-ink);
}
.q-feature-meta-line {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 8px;
  margin: 0 !important;
  font-size: 12px;
  color: var(--qh-ink-subtle);
}
.q-feature-note {
  margin: 0 !important;
  padding: 7px 10px;
  border-radius: var(--qh-radius-sm);
  background: var(--qh-surface);
  font-size: 12.5px;
  line-height: 1.45;
  color: var(--qh-ink-muted);
}
.q-feature-foot {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: auto;
  padding-top: 8px;
  border-top: 1px solid var(--qh-border);
}
.q-os-all {
  margin: 0 !important;
  font-size: 12.5px;
  color: var(--qh-ink-muted);
}
.q-os-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin: 0 !important;
  padding: 0 !important;
  list-style: none !important;
}
.q-os-tags li {
  margin: 0 !important;
  padding: 2px 7px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-pill);
  font-size: 11px;
  font-weight: 600;
  color: var(--qh-ink-muted);
  background: var(--qh-surface);
}
.q-os-tags li.unavailable {
  border-style: dashed;
  opacity: 0.72;
}
.q-feature-link {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-height: 44px;
  font-size: 13.5px;
  font-weight: 650;
  color: var(--qh-accent);
  text-decoration: none;
}

.q-more-wrap {
  display: flex;
  justify-content: center;
  margin-top: 14px;
}

.q-explorer-empty {
  display: grid;
  justify-items: center;
  gap: 8px;
  padding: 24px 16px;
  border: 1px dashed var(--qh-border-strong);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-surface);
  text-align: center;
  color: var(--qh-ink-muted);
}
.q-explorer-empty strong {
  color: var(--qh-ink);
  font-size: 16px;
}
.q-explorer-empty p {
  margin: 0 !important;
  font-size: 14px;
}

.q-upcoming-box {
  margin-top: 16px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-bg);
  overflow: hidden;
}
.q-upcoming-box summary {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 52px;
  padding: 10px 14px;
  cursor: pointer;
  list-style: none;
}
.q-upcoming-box summary::-webkit-details-marker {
  display: none;
}
.q-upcoming-box summary strong {
  display: block;
  font-size: 14px;
  color: var(--qh-ink);
}
.q-upcoming-box summary small {
  display: block;
  font-size: 12.5px;
  color: var(--qh-ink-muted);
}
.q-upcoming-box[open] summary svg {
  transform: rotate(180deg);
}
.q-upcoming-list {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
  margin: 0 !important;
  padding: 0 14px 14px !important;
  list-style: none !important;
}
.q-upcoming-list li {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  margin: 0 !important;
  padding: 12px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-md);
  background: var(--qh-surface);
}
.q-upcoming-list strong {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  font-size: 14px;
  color: var(--qh-ink);
}
.q-upcoming-list p {
  margin: 4px 0 6px !important;
  font-size: 13px;
  line-height: 1.45;
  color: var(--qh-ink-muted);
}
.q-upcoming-list a {
  font-size: 13px;
  font-weight: 600;
}

@media (max-width: 767px) {
  .q-explorer-top {
    gap: 8px;
    padding: 10px;
  }
  /* One row for the four systems, at every phone width. */
  .q-os-pills {
    display: grid;
    grid-template-columns: .7fr 1.2fr 1fr .9fr;
    gap: 4px;
    width: 100%;
  }
  .q-os-pills .q-pill-btn {
    padding: 0 2px;
    border-radius: var(--qh-radius-md);
    font-size: 13px;
  }
  .q-explorer-bar {
    min-height: 0;
    margin: 10px 2px;
  }
  .q-cat-select-wrap {
    max-width: none;
    width: 100%;
  }
  .q-feature-grid,
  .q-upcoming-list {
    grid-template-columns: minmax(0, 1fr);
  }
  .q-more-wrap .qh-btn {
    width: 100%;
  }
}
</style>
