<script setup>
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href } from './nav.js'
import { CURRENT_RELEASE, capabilities, categories, isInRelease, platformFilters } from './catalog.js'
import { searchCatalog } from './featureSearch.js'

const query = ref('')
const category = ref('all')
const platform = ref('all')
const releaseOnly = ref(false)
const showAll = ref(false)
let hydrated = false
// Only useful while something on this page is not in the download yet.
const someUnreleased = capabilities.some(item => !isInRelease(item.minVersion))

const search = subject =>
  searchCatalog({ query: query.value, category: subject, platform: platform.value, releaseOnly: releaseOnly.value })
const results = computed(() => search(category.value))

const subjectIcons = { all: 'search', pdf: 'pdf', data: 'table', documents: 'text', images: 'image', media: 'media', care: 'gauge', files: 'layers', dev: 'code' }
// How much each subject holds for the same words and system, so an empty one is seen before it is opened.
const counts = computed(() => {
  const found = search('all').supported
  return Object.fromEntries(categories.map(({ id }) => [id, id === 'all' ? found.length : found.filter(item => item.category === id).length]))
})
const subject = computed(() => categories.find(c => c.id === category.value))

// Cards are short. Where to find a tool, its files and its limits open below it.
const opened = reactive(new Set())
const toggle = id => { if (!opened.delete(id)) opened.add(id) }

const hasFilters = computed(() =>
  Boolean(query.value.trim() || category.value !== 'all' || platform.value !== 'all' || releaseOnly.value)
)

const visibleSupported = computed(() => {
  if (hasFilters.value || showAll.value) return results.value.supported
  // One of each subject, so that a first look shows how much there is.
  const seen = new Set()
  return results.value.supported.filter(item => !seen.has(item.category) && seen.add(item.category))
})

const hiddenCount = computed(() =>
  Math.max(0, results.value.supported.length - visibleSupported.value.length)
)

const platformLabel = { windows: 'Windows', macos: 'macOS', linux: 'Linux' }
// Naming the systems one by one only helps when they differ.
const everywhere = item => Object.keys(platformLabel).every(os => item.platforms[os] === 'supported')
const systemsNote = item => {
  const there = Object.keys(platformLabel).filter(os => item.platforms[os] !== 'unavailable')
  const names = there.map(os => platformLabel[os]).join(' and ')
  return there.length === 3 ? '' : there.length === 1 ? names + ' only' : names
}
const statusLabel = {
  supported: '',
  optional: 'Optional setup',
  experimental: 'Not tried on a real computer yet'
}
// What a person should know before opening the card. The same words for several systems are said once.
const cautions = item => Object.entries(statusLabel).flatMap(([status, label]) => {
  const systems = Object.keys(platformLabel).filter(os => label && item.platforms[os] === status)
  return systems.length ? `${systems.map(os => platformLabel[os]).join(' and ')}: ${label.toLowerCase()}` : []
})

// The address holds everything, so the back button brings it back and a fresh visit starts clean.
function readAddress() {
  const params = new URLSearchParams(window.location.search)
  query.value = params.get('q') || ''
  category.value = categories.some(c => c.id === params.get('cat')) ? params.get('cat') : 'all'
  platform.value = platformFilters.some(p => p.id === params.get('os')) ? params.get('os') : 'all'
  releaseOnly.value = someUnreleased && params.get('rel') === '1'
  showAll.value = params.get('all') === '1'
  opened.clear()
  for (const id of (params.get('open') || '').split(',')) if (capabilities.some(item => item.id === id)) opened.add(id)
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
  if (showAll.value) url.searchParams.set('all', '1')
  else url.searchParams.delete('all')
  if (opened.size) url.searchParams.set('open', [...opened].join(','))
  else url.searchParams.delete('open')
  if (url.href !== window.location.href) window.history.replaceState(window.history.state, '', url.pathname + url.search + url.hash)
}

function reset() {
  query.value = ''
  category.value = 'all'
  platform.value = 'all'
  releaseOnly.value = false
  showAll.value = false
  opened.clear()
}

watch([query, category, platform, releaseOnly, showAll, opened], syncState)

onMounted(async () => {
  readAddress()
  hydrated = true
  syncState()
  window.addEventListener('popstate', readAddress)
  // Coming back from a guide: the place is kept with the address, but the longer list only stands now.
  const place = window.history.state?.scrollPosition
  if (place && !window.location.hash) {
    await nextTick()
    requestAnimationFrame(() => window.scrollTo({ top: place }))
  }
})

onUnmounted(() => {
  window.removeEventListener('popstate', readAddress)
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

    <!-- A phone has the same choice in the list above, where it takes one line. -->
    <div class="q-subjects" role="group" aria-label="Choose a subject">
      <button
        v-for="cat in categories"
        :key="cat.id"
        type="button"
        class="q-subject"
        :class="{ 'is-empty': !counts[cat.id] }"
        :aria-pressed="category === cat.id"
        @click="category = cat.id"
      >
        <Icon :name="subjectIcons[cat.id]" :size="18" />
        <span>{{ cat.label }}</span>
        <small>{{ counts[cat.id] }}<span class="visually-hidden"> {{ counts[cat.id] === 1 ? 'feature' : 'features' }}</span></small>
      </button>
    </div>

    <div class="q-explorer-bar">
      <p class="q-explorer-count" role="status" aria-live="polite">
        <template v-if="results.supported.length">
          <strong>{{ results.supported.length }}</strong>
          {{ results.supported.length === 1 ? 'result' : 'results' }}
          <template v-if="category !== 'all'"> in {{ subject.label }}</template>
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
        <a :href="withBase(href(notice.link))">{{ notice.linkLabel }} →</a>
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
        <a :href="withBase(href(item.link))">See platform details →</a>
      </div>
    </div>

    <!-- What was found. The whole card opens the guide, with one link for the keyboard. -->
    <h2 class="visually-hidden">Results</h2>
    <ul v-if="visibleSupported.length" class="q-feature-grid">
      <li v-for="item in visibleSupported" :key="item.id" class="q-feature-card" :class="{ open: opened.has(item.id) }">
        <span class="q-chip"><Icon :name="item.icon" :size="18" /></span>
        <div class="q-feature-body">
          <h3><a :href="withBase(href(item.link))">{{ item.name }}</a></h3>
          <p v-if="item.matchedTool && item.matchedTool !== item.name" class="q-feature-path">Tool: {{ item.matchedTool }}</p>
          <p class="q-feature-summary">{{ item.summary }}</p>
          <p v-if="item.requiresVersion || !everywhere(item)" class="q-feature-tags">
            <span v-if="item.requiresVersion" class="qh-pill qh-pill-upcoming">Not in the download yet</span>
            <span v-if="systemsNote(item)" class="qh-pill qh-pill-subtle">{{ systemsNote(item) }}</span>
            <span v-for="caution in cautions(item)" :key="caution" class="qh-pill qh-pill-upcoming">{{ caution }}</span>
          </p>
          <p v-if="platform !== 'all' && item.platformNotes?.[platform]" class="q-feature-note">
            <strong>{{ platformLabel[platform] }}:</strong> {{ item.platformNotes[platform] }}
          </p>
        </div>
        <button
          type="button"
          class="q-feature-toggle"
          :aria-expanded="opened.has(item.id)"
          :aria-controls="`about-${item.id}`"
          :aria-label="`Details of ${item.name}`"
          title="Details"
          @click="toggle(item.id)"
        ><Icon name="chevron" :size="18" /></button>

        <dl v-show="opened.has(item.id)" :id="`about-${item.id}`" class="q-feature-details">
          <div>
            <dt>In the app</dt>
            <dd v-if="item.renamed && item.matchedTool && item.matchedTool !== item.name">In All tools, search for <strong>{{ item.matchedTool }}</strong>.</dd>
            <dd v-else>{{ item.path }}</dd>
          </div>
          <div><dt>Files</dt><dd>{{ item.inputsOutputs }}</dd></div>
          <div><dt>Connection</dt><dd>{{ item.offlineNote }}</dd></div>
          <div><dt>Good to know</dt><dd>{{ item.limitation }}</dd></div>
          <div>
            <dt>Systems</dt>
            <dd v-if="everywhere(item)">Windows, macOS and Linux</dd>
            <dd v-else>
              <ul class="q-os-tags">
                <li
                  v-for="(label, os) in platformLabel"
                  :key="os"
                  :class="{ unavailable: item.platforms[os] === 'unavailable' }"
                >
                  {{ label }}<template v-if="item.platforms[os] === 'unavailable'"> (not available)</template><template v-else-if="statusLabel[item.platforms[os]]"> · {{ statusLabel[item.platforms[os]] }}</template>
                </li>
              </ul>
            </dd>
          </div>
        </dl>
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
        <a :href="withBase(href(item.link))">Open guide →</a>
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

.q-subjects {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
  margin-top: 14px;
}
.q-subject {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  min-height: 48px;
  padding: 6px 14px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-md);
  background: var(--qh-surface-elevated);
  color: var(--qh-ink);
  font-size: 14px;
  font-weight: 600;
  line-height: 1.25;
  text-align: left;
  cursor: pointer;
  transition: border-color .15s, background-color .15s, color .15s;
}
.q-subject svg {
  flex: none;
  color: var(--qh-accent);
}
.q-subject > span {
  flex: 1;
  min-width: 0;
}
.q-subject small {
  font-size: 12.5px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--qh-ink-subtle);
}
.q-subject:hover {
  border-color: var(--qh-accent);
}
.q-subject.is-empty:not([aria-pressed='true']) > :is(span, svg) {
  opacity: .6;
}
.q-subject[aria-pressed='true'] {
  border-color: var(--qh-accent);
  background: var(--qh-accent);
  color: var(--qh-accent-ink);
}
.q-subject[aria-pressed='true'] :is(svg, small) {
  color: inherit;
}

.q-explorer-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  /* The button to reset comes and goes without moving the list. */
  min-height: 44px;
  margin: 8px 2px;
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

h2.visually-hidden {
  position: absolute;
  margin: 0;
  padding: 0;
  border: 0;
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
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-content: start;
  column-gap: 14px;
  margin: 0 !important;
  padding: 16px 8px 16px 16px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-surface-elevated);
  transition: border-color .18s, box-shadow .18s, transform .18s;
}
.q-feature-card:hover {
  border-color: color-mix(in srgb, var(--qh-accent) 45%, var(--qh-border));
  box-shadow: var(--qh-shadow-md);
  transform: translateY(-1px);
}
.q-feature-card.open {
  border-color: var(--qh-border-strong);
}
.q-feature-body {
  min-width: 0;
}
.q-feature-card h3 {
  margin: 0 !important;
  font-size: 15.5px !important;
  font-weight: 700;
  line-height: 1.35;
  letter-spacing: -.01em;
}
.q-feature-card h3 a {
  color: var(--qh-ink);
  font-weight: 700;
  text-decoration: none;
}
.q-feature-card:hover h3 a {
  color: var(--qh-accent);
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
.q-feature-path {
  margin: 2px 0 0 !important;
  font-size: 12.5px;
  line-height: 1.35;
  color: var(--qh-accent);
  font-weight: 600;
}
.q-feature-summary {
  display: -webkit-box;
  overflow: hidden;
  margin: 3px 0 0 !important;
  font-size: 13.5px;
  line-height: 1.5;
  color: var(--qh-ink-muted);
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  line-clamp: 2;
}
.q-feature-card.open .q-feature-summary {
  display: block;
}
.q-feature-tags .qh-pill {
  white-space: normal;
}
.q-feature-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin: 8px 0 0 !important;
}
.q-feature-note {
  margin: 8px 0 0 !important;
  font-size: 12.5px;
  line-height: 1.45;
  color: var(--qh-ink-muted);
}
/* Above the link that covers the card. */
.q-feature-toggle {
  position: relative;
  z-index: 1;
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  margin-top: -4px;
  border-radius: var(--qh-radius-md);
  color: var(--qh-ink-subtle);
  cursor: pointer;
  transition: background-color .15s, color .15s;
}
.q-feature-toggle:hover {
  background: var(--qh-accent-soft);
  color: var(--qh-accent);
}
.q-feature-toggle svg {
  transition: transform .2s;
}
.q-feature-toggle[aria-expanded='true'] svg {
  transform: rotate(180deg);
}
.q-feature-details {
  position: relative;
  z-index: 1;
  grid-column: 1 / -1;
  display: grid;
  gap: 8px;
  margin: 14px 8px 0 0;
  padding: 12px 14px;
  border-radius: var(--qh-radius-md);
  background: var(--qh-surface);
  font-size: 13px;
  line-height: 1.5;
}
.q-feature-details > div {
  display: grid;
  grid-template-columns: 92px minmax(0, 1fr);
  gap: 10px;
}
.q-feature-details dt {
  font-weight: 600;
  color: var(--qh-ink-subtle);
}
.q-feature-details dd {
  margin: 0;
  color: var(--qh-ink);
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

@media (min-width: 768px) {
  .q-explorer-top {
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
  }
  .q-cat-select-wrap {
    display: none;
  }
}
@media (max-width: 767px) {
  .q-subjects {
    display: none;
  }
  .q-feature-card {
    padding: 14px 4px 14px 14px;
    column-gap: 12px;
  }
  .q-feature-details {
    margin-right: 10px;
  }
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
  .q-feature-grid {
    grid-template-columns: minmax(0, 1fr);
  }
  .q-more-wrap .qh-btn {
    width: 100%;
  }
}
</style>

<!-- The guides below the finder come from tools.md, so they stay in search and keep their addresses. -->
<style>
.q-guide-index {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 200px), 1fr));
  gap: 12px;
  margin-top: 18px;
}
.q-guide-index > section {
  padding: 18px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-surface);
}
.vp-doc .q-guide-index h3 {
  margin: 0 0 8px;
  font-size: 15.5px;
  font-weight: 700;
  line-height: 1.35;
}
.vp-doc .q-guide-index h4 {
  margin: 0;
  padding: 4px 0;
  font-size: 14px;
  font-weight: 600;
}
.vp-doc .q-guide-index p {
  margin: 8px 0 0;
  font-size: 13px;
  line-height: 1.65;
  color: var(--qh-ink-muted);
}
.vp-doc .q-guide-index a:not(.header-anchor) {
  text-decoration-color: transparent;
}
.vp-doc .q-guide-index a:not(.header-anchor):hover {
  text-decoration-color: currentColor;
}
</style>
