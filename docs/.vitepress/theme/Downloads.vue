<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import release from '../release-assets.json'
import { RELEASE_DATE } from './catalog.js'

const downloadBase = 'https://github.com/golam-sorwar/QuireHut/releases/latest/download/'
const feedbackUrl = 'https://github.com/golam-sorwar/QuireHut/issues/new/choose'
const discussionsUrl = 'https://github.com/golam-sorwar/QuireHut/discussions'
const supportEmail = 'info@golamsorwar.com'
const canonicalStartUrl = 'https://quirehut.golamsorwar.com/start.html'

const copyStatus = ref('')
const linkCopyStatus = ref('')
const canShare = ref(false)
let copyTimer
let linkTimer

async function copyEmail() {
  clearTimeout(copyTimer)
  try {
    await navigator.clipboard.writeText(supportEmail)
    copyStatus.value = 'Copied'
  } catch {
    copyStatus.value = 'Select the email to copy it'
  }
  copyTimer = setTimeout(() => {
    copyStatus.value = ''
  }, 2500)
}

async function copyDownloadPageLink() {
  clearTimeout(linkTimer)
  const url = typeof window !== 'undefined' ? window.location.href : canonicalStartUrl
  try {
    await navigator.clipboard.writeText(url)
    linkCopyStatus.value = 'Download page link copied'
  } catch {
    linkCopyStatus.value = `Copy this address: ${canonicalStartUrl}`
  }
  linkTimer = setTimeout(() => {
    linkCopyStatus.value = ''
  }, 4000)
}

async function shareDownloadPageLink() {
  const url = typeof window !== 'undefined' ? window.location.href : canonicalStartUrl
  try {
    await navigator.share({
      title: 'Download QuireHut for Windows, macOS or Linux',
      text: 'Edit PDFs, shrink photos, compare spreadsheets and trim videos in one free app for Windows, Mac and Linux.',
      url
    })
  } catch (err) {
    // Cancelling the native share sheet must never silently overwrite the clipboard.
    if (err?.name === 'AbortError') return
    await copyDownloadPageLink()
  }
}

const sizeOf = file => release.assets[file]?.size || ''
const hasStandardWindows = computed(() => Boolean(sizeOf('QuireHut-windows-x64-standard-setup.exe')))
const sizeRange = computed(() => {
  const sizes = Object.values(release.assets).map(asset => Math.round(asset.bytes / 1_000_000))
  return `${Math.min(...sizes)}–${Math.max(...sizes)} MB`
})

const platforms = computed(() => [
  {
    id: 'windows',
    name: 'Windows',
    requirements: 'Windows 10 or 11 · 64-bit (x64)',
    icon: 'M3 4l8-1v8H3zm10-1 8-1v9h-8zM3 13h8v8l-8-1zm10 0h8v9l-8-1z',
    note: hasStandardWindows.value
      ? 'Not sure, or no internet on that PC? Choose Full offline. Standard is smaller and works on Windows 11, and on Windows 10 with Microsoft WebView2.'
      : `Release ${release.tag} ships one complete Windows installer (Full offline) with everything included.`,
    files: [
      {
        label: 'Windows Standard',
        file: 'QuireHut-windows-x64-standard-setup.exe',
        steps: 'Uses Microsoft WebView2 already on your PC. Setup checks first and changes nothing if missing.'
      },
      {
        label: 'Windows Full offline',
        file: 'QuireHut-windows-x64-setup.exe',
        steps: 'Run the installer and follow the steps. Set-up needs no internet: everything is included.'
      }
    ]
  },
  {
    id: 'macos',
    name: 'macOS',
    requirements: 'macOS 12 or later',
    icon: 'M2 3h20v15H2zM3 14h18M10 18l-1 3h6l-1-3M7 21h10',
    note: 'Open Apple menu → About This Mac. Choose Apple silicon for an Apple chip (M1 or later) or Intel for an Intel processor.',
    files: [
      {
        label: 'Mac · Apple silicon',
        file: 'QuireHut-macos-apple-silicon.dmg',
        steps: 'Apple M1, M2, M3, M4 or later.'
      },
      {
        label: 'Mac · Intel',
        file: 'QuireHut-macos-intel.dmg',
        steps: 'Intel processor.'
      }
    ]
  },
  {
    id: 'linux',
    name: 'Linux',
    requirements: '64-bit (x64)',
    icon: 'M2 3h20v18H2zM6 8l4 4-4 4m7 0h5',
    note: 'Use .deb on Ubuntu 24.04+ or Debian 13+, or the AppImage on other recent 64-bit distributions.',
    files: [
      {
        label: 'Ubuntu / Debian (.deb)',
        file: 'QuireHut-linux-x64.deb',
        steps: 'Ubuntu 24.04 or Debian 13 and later. Open with your software installer.'
      },
      {
        label: 'Linux AppImage',
        file: 'QuireHut-linux-x64.AppImage',
        steps: 'Other recent 64-bit distributions. Allow execution in Properties, then open.'
      }
    ],
    optional: sizeOf('QuireHut-linux-x64-setup.tar.gz')
      ? {
          label: 'Optional graphical setup (.tar.gz)',
          file: 'QuireHut-linux-x64-setup.tar.gz',
          steps: 'Self-contained setup archive for 64-bit Linux with GTK 3 and Python 3 (PyGObject). Extract and run the installer inside.'
        }
      : null
  }
])

const suggested = ref('')
const selected = ref('')

const hashToName = {
  '#download-windows': 'Windows',
  '#download-macos': 'macOS',
  '#download-linux': 'Linux'
}

function scrollToSection(id) {
  if (typeof document === 'undefined' || !id) return
  nextTick(() => {
    requestAnimationFrame(() => {
      const el = document.getElementById(id)
      if (!el) return
      const navHeight = (document.querySelector('.VPNavBar')?.getBoundingClientRect().height || 64) +
        (document.querySelector('.VPLocalNav')?.getBoundingClientRect().height || 0)
      const top = el.getBoundingClientRect().top + window.scrollY - navHeight - 16
      window.scrollTo({ top: Math.max(0, top), behavior: 'auto' })
    })
  })
}

function syncFromHash(shouldScroll = false) {
  if (typeof window === 'undefined') return
  const hash = window.location.hash
  const mapped = hashToName[hash]
  if (mapped) {
    selected.value = mapped
    if (shouldScroll) scrollToSection(hash.slice(1))
  } else if (!hash) {
    selected.value = ''
  }
}

function choosePlatform(os, event) {
  selected.value = os.name
  const targetHash = '#download-' + os.id
  if (window.location.hash === targetHash) {
    event?.preventDefault()
    scrollToSection('download-' + os.id)
  } else {
    // Let the anchor update location.hash naturally, then guarantee exact scroll position after render.
    scrollToSection('download-' + os.id)
  }
}

// The installers for this computer come first. The three buttons keep their places.
const ordered = computed(() => {
  const own = platforms.value.find(os => os.name === suggested.value)
  return own ? [own, ...platforms.value.filter(os => os !== own)] : platforms.value
})

const highlighted = computed(() => selected.value || (suggested.value !== 'mobile' ? suggested.value : ''))

function onHashOrPop() {
  syncFromHash(true)
}

onMounted(() => {
  canShare.value = typeof navigator.share === 'function'
  const agent = navigator.userAgent
  if (/Android|Mobile|iPhone|iPad|iPod/i.test(agent) || (/Macintosh/.test(agent) && navigator.maxTouchPoints > 1)) {
    suggested.value = 'mobile'
  } else if (/Windows NT/.test(agent)) suggested.value = 'Windows'
  else if (/Macintosh/.test(agent)) suggested.value = 'macOS'
  else if (/Linux/.test(agent)) suggested.value = 'Linux'
  syncFromHash(Boolean(hashToName[window.location.hash]))
  window.addEventListener('hashchange', onHashOrPop)
  window.addEventListener('popstate', onHashOrPop)
})

onBeforeUnmount(() => {
  clearTimeout(copyTimer)
  clearTimeout(linkTimer)
  if (typeof window !== 'undefined') {
    window.removeEventListener('hashchange', onHashOrPop)
    window.removeEventListener('popstate', onHashOrPop)
  }
})
</script>

<template>
  <div class="downloads">
    <p class="release-line">
      <span class="release-badge">{{ release.tag }}</span>
      <span>Published <time :datetime="release.publishedAt">{{ RELEASE_DATE }}</time></span>
      <span>{{ sizeRange }}, free</span>
    </p>

    <div v-if="suggested === 'mobile'" class="mobile-notice" role="region" aria-label="Desktop app notice">
      <strong>QuireHut runs on Windows, macOS and Linux computers</strong>
      <p>Send this page to your computer and open it there.</p>
      <div class="mobile-actions">
        <button type="button" class="mobile-btn mobile-btn-primary" @click="copyDownloadPageLink">
          <Icon name="copy" :size="16" />Copy link
        </button>
        <button v-if="canShare" type="button" class="mobile-btn" @click="shareDownloadPageLink">
          <Icon name="share" :size="16" />Share link
        </button>
      </div>
      <p v-if="linkCopyStatus" class="mobile-status" role="status" aria-live="polite">{{ linkCopyStatus }}</p>
    </div>

    <nav class="platform-jump" aria-label="Choose your system">
      <a
        v-for="os in platforms"
        :key="os.id"
        :href="'#download-' + os.id"
        :class="{ current: highlighted === os.name }"
        @click="choosePlatform(os, $event)"
      >
        <svg width="22" height="22" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.6" fill="none" stroke-linejoin="round" aria-hidden="true"><path :d="os.icon" /></svg>
        <span>{{ os.name }}</span>
        <span v-if="suggested === os.name" class="visually-hidden">(this computer)</span>
      </a>
    </nav>

    <section
      v-for="os in ordered"
      :id="'download-' + os.id"
      :key="os.name"
      :aria-labelledby="'download-heading-' + os.id"
      :class="{ suggested: highlighted === os.name }"
    >
      <div class="platform">
        <svg width="20" height="20" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.6" fill="none" stroke-linejoin="round" aria-hidden="true">
          <path :d="os.icon" />
        </svg>
        <h2 :id="'download-heading-' + os.id" class="platform-name">{{ os.name }}</h2>
        <span class="platform-req">{{ os.requirements }}</span>
        <small v-if="highlighted === os.name && suggested === os.name">For this computer</small>
        <small v-else-if="highlighted === os.name">Selected</small>
      </div>
      <p v-if="os.note" class="platform-note">{{ os.note }}</p>
      <div class="options">
        <div v-for="item in os.files.filter(item => sizeOf(item.file))" :key="item.file" class="option-card">
          <a :href="downloadBase + item.file" :aria-label="`Download ${item.label} (${sizeOf(item.file)})`">
            <svg width="18" height="18" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5" />
            </svg>
            <span>Download {{ item.label }}</span>
            <span class="size">{{ sizeOf(item.file) }}</span>
          </a>
          <code class="filename">{{ item.file }}</code>
          <p v-if="item.steps">{{ item.steps }}</p>
        </div>
      </div>
      <div v-if="os.optional" class="optional-option">
        <div class="optional-copy">
          <strong>{{ os.optional.label }}</strong>
          <p>{{ os.optional.steps }}</p>
          <code class="filename optional-filename">{{ os.optional.file }}</code>
        </div>
        <a class="optional-link" :href="downloadBase + os.optional.file" :aria-label="`Download archive · ${sizeOf(os.optional.file)} — ${os.optional.label}`">
          Download archive · {{ sizeOf(os.optional.file) }}
        </a>
      </div>
      <p v-if="os.name === 'macOS'" class="platform-footnote">Open the disk image and drag QuireHut to <strong>Applications</strong>, then launch it from there.</p>
    </section>

    <div class="safety-notice" role="note" aria-label="Before you open the installer">
      <strong>Your computer may warn you at the first start</strong>
      <p>
        The installers are not signed yet, so Windows and macOS may say that the publisher is unknown. Check that the file came from GitHub, compare it with
        <a :href="release.checksumsUrl">SHA256SUMS.txt</a> and read the
        <a :href="withBase('/download-safety.html')">download safety guide</a>. Keep device protections on.
      </p>
    </div>

    <p class="release-links">
      <a :href="release.releaseUrl">Release notes</a>
      <a :href="release.checksumsUrl">SHA-256 checksums</a>
      <a :href="withBase('/download-safety.html')">Download safety</a>
    </p>

    <div class="testing-note">
      <p>
        <strong>Testing status:</strong> Linux has had the most hands-on testing so far; Windows and Mac installers passed automated checks.
        Need help? <a :href="feedbackUrl">Open an issue</a>, join <a :href="discussionsUrl">Discussions</a>, or email
        <a class="email-link" :href="`mailto:${supportEmail}`">{{ supportEmail }}</a>
        <button type="button" class="copy-email" :aria-label="`Copy ${supportEmail}`" @click="copyEmail">
          <Icon name="copy" :size="13" />
          <span aria-live="polite">{{ copyStatus || 'Copy' }}</span>
        </button>
        (made-up example files only).
      </p>
    </div>
  </div>
</template>

<style scoped>
.downloads .release-line { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 14px; margin: 18px 0 14px; font-size: 14px; line-height: 1.5; color: var(--qh-ink-muted) }
.release-links { display: flex; flex-wrap: wrap; gap: 0 20px; margin: 12px 0 0; font-size: 14px }
.release-links a { display: inline-flex; align-items: center; min-height: 44px; color: var(--qh-accent); font-weight: 600; text-decoration: underline; text-underline-offset: 3px }
.release-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 10px;
  border-radius: var(--qh-radius-pill);
  background: var(--qh-accent);
  color: var(--qh-accent-ink);
  font-size: 12.5px;
  font-weight: 700;
}

.mobile-notice {
  margin: 0 0 14px;
  padding: 16px;
  border: 1px solid var(--qh-accent);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-accent-soft);
  color: var(--qh-ink);
}
.mobile-notice strong { display: block; font-size: 15px; line-height: 1.35 }
.mobile-notice p { margin: 5px 0 0; font-size: 13.5px; line-height: 1.5; color: var(--qh-ink-muted) }
.mobile-actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 10px }
.mobile-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  min-height: 44px;
  padding: 0 15px;
  border: 1px solid var(--qh-border-strong);
  border-radius: var(--qh-radius-pill);
  background: var(--qh-bg);
  color: var(--qh-ink);
  font-size: 14px;
  font-weight: 650;
  text-decoration: none;
  cursor: pointer;
}
.mobile-btn:hover { border-color: var(--qh-accent); color: var(--qh-accent) }
.mobile-btn-primary {
  border-color: var(--qh-accent);
  background: var(--qh-accent);
  color: var(--qh-accent-ink);
}
.mobile-btn-primary:hover { background: var(--qh-accent-hover); color: var(--qh-accent-ink) }
.mobile-status { margin-top: 8px !important; font-size: 13px !important; font-weight: 600; color: var(--qh-accent) !important; overflow-wrap: anywhere }

.safety-notice {
  margin: 14px 0;
  padding: 14px 16px;
  border: 1px solid var(--qh-amber-border);
  border-left: 4px solid var(--q-amber);
  border-radius: var(--qh-radius-md);
  background: var(--qh-amber-bg);
  color: var(--qh-ink);
  font-size: 13.5px;
}
.safety-notice strong { display: block; margin-bottom: 3px; color: var(--qh-amber-ink) }
.safety-notice p { margin: 0; line-height: 1.5; color: var(--qh-ink-muted) }
.safety-notice a { color: var(--qh-accent); font-weight: 600; text-decoration: underline; text-underline-offset: 2px }

.platform-jump { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 10px; margin: 0 0 16px }
.platform-jump a {
  display: grid;
  justify-items: center;
  align-content: center;
  gap: 6px;
  min-height: 84px;
  padding: 12px 6px;
  border: 1px solid var(--qh-border-strong);
  border-radius: var(--qh-radius-lg);
  background: var(--qh-bg);
  color: var(--qh-ink);
  font-size: 15px;
  font-weight: 650;
  text-align: center;
  text-decoration: none;
  transition: border-color .15s, background .15s;
}
.platform-jump svg { color: var(--qh-accent) }
.platform-jump a:hover,
.platform-jump a.current { border-color: var(--qh-accent); background: var(--qh-accent-soft) }
.platform-jump a.current { box-shadow: inset 0 0 0 1px var(--qh-accent) }

.downloads section {
  scroll-margin-top: 128px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-lg);
  padding: 18px;
  margin: 12px 0;
  color: var(--qh-ink-muted);
  font-size: 13.5px;
  background: var(--qh-bg);
}
.downloads section.suggested { border-color: var(--qh-accent); background: var(--qh-accent-soft) }
.downloads section p { line-height: 1.5; margin: 6px 0 0 }
.platform { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px }
.platform svg { flex: none; color: var(--qh-accent) }
.downloads .platform-name {
  margin: 0 !important;
  padding: 0 !important;
  border: 0 !important;
  font-size: 18px !important;
  font-weight: 700;
  line-height: 1.25 !important;
  color: var(--qh-ink);
}
.platform-req { font-size: 13px; color: var(--qh-ink-muted) }
.platform small {
  margin-left: auto;
  padding: 2px 9px;
  border-radius: var(--qh-radius-pill);
  background: var(--qh-bg);
  border: 1px solid var(--qh-accent);
  font-size: 11.5px;
  font-weight: 650;
  color: var(--qh-accent);
}
.options { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 230px), 1fr)); gap: 12px; margin-top: 12px }
.option-card { display: flex; flex-direction: column }
.options a {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: 6px 8px;
  padding: 10px 14px;
  min-height: 46px;
  background: var(--qh-accent);
  color: var(--qh-accent-ink);
  border-radius: var(--qh-radius-pill);
  font-weight: 650;
  line-height: 1.3;
  text-align: center;
  text-decoration: none;
}
.options a:hover { background: var(--qh-accent-hover); color: var(--qh-accent-ink); text-decoration: underline }
.options svg { flex: none }
.options .size { flex: 0 0 auto }
.options a::after { content: ''; order: 1; flex: 0 0 100%; height: 0; margin-top: -10px }
.options .size { order: 2 }
.size {
  padding: 1px 8px;
  border-radius: var(--qh-radius-pill);
  background: #ffffff2e;
  font-size: 12px;
  font-weight: 700;
  white-space: nowrap;
}
.dark .size { background: #0e162624 }
.filename { display: block; font-family: var(--q-mono); font-size: 12px; margin-top: 5px; padding: 0; background: transparent; color: var(--qh-ink-muted); overflow-wrap: anywhere; text-align: center }

.optional-option {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px 14px;
  margin-top: 14px;
  padding-top: 12px;
  border-top: 1px dashed var(--qh-border);
}
.optional-copy { flex: 1 1 240px }
.optional-copy strong { color: var(--qh-ink); font-size: 13.5px }
.optional-copy p { margin: 3px 0 0; font-size: 13px }
.optional-filename { text-align: left; margin-top: 4px }
.optional-link {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 44px;
  padding: 8px 14px;
  border: 1px solid var(--qh-accent);
  border-radius: var(--qh-radius-pill);
  color: var(--qh-accent);
  font-weight: 650;
  font-size: 13px;
  text-decoration: none;
  text-align: center;
}
.optional-link:hover { background: var(--qh-accent-soft); text-decoration: underline }

.testing-note {
  margin: 12px 0 0;
  padding: 12px 14px;
  border-radius: var(--qh-radius-md);
  border: 1px solid var(--qh-border);
  background: var(--qh-surface);
  color: var(--qh-ink-muted);
  font-size: 13px;
  line-height: 1.5;
}
.testing-note p { margin: 0 }
.testing-note strong { color: var(--qh-ink) }
.testing-note a { color: var(--qh-accent); font-weight: 600; text-decoration: underline; text-underline-offset: 2px }
.email-link { user-select: all }
.copy-email {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-height: 44px;
  margin: 0 4px 0 6px;
  padding: 0 11px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-pill);
  background: var(--qh-bg);
  color: var(--qh-ink);
  font-size: 12px;
  font-weight: 600;
  line-height: 1;
  vertical-align: middle;
  cursor: pointer;
}
.copy-email:hover { border-color: var(--qh-accent); background: var(--qh-accent-soft) }

@media (max-width: 640px) {
  .downloads section { padding: 14px }
  .release-line { font-size: 13px }
  .platform-jump { gap: 6px }
  .platform-jump a { min-height: 76px; font-size: 14px }
  .platform small { margin-left: 0 }
  .optional-link { width: 100% }
  .mobile-btn { flex: 1 1 120px }
  .mobile-notice { padding: 14px }
}
</style>
