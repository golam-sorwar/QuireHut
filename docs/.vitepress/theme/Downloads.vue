<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import release from '../release-assets.json'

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
      text: 'Free, open-source offline desktop tools for PDFs, images, spreadsheets and media.',
      url
    })
  } catch {
    await copyDownloadPageLink()
  }
}

onBeforeUnmount(() => {
  clearTimeout(copyTimer)
  clearTimeout(linkTimer)
})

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
      ? 'Choose Standard if Microsoft WebView2 is already on your PC, or Full offline if you want everything bundled.'
      : `Release ${release.tag} ships one complete Windows installer (Full offline) with everything included.`,
    files: [
      {
        label: 'Windows Standard',
        file: 'QuireHut-windows-x64-standard-setup.exe',
        steps: 'Recommended if Microsoft WebView2 is already installed. Setup uses the copy on your computer.'
      },
      {
        label: 'Windows Full offline',
        file: 'QuireHut-windows-x64-setup.exe',
        steps: 'Run the installer and follow the steps. Includes everything needed offline.'
      }
    ]
  },
  {
    id: 'macos',
    name: 'macOS',
    requirements: 'macOS 12 or later',
    icon: 'M2 3h20v15H2zM3 14h18M10 18l-1 3h6l-1-3M7 21h10',
    note: 'Check Apple menu → About This Mac. Choose Apple silicon for an Apple chip (M1 or later) or Intel for an Intel processor.',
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
        steps: 'Ubuntu 24.04 or Debian 13 and later. Open with the package installer.'
      },
      {
        label: 'Linux AppImage',
        file: 'QuireHut-linux-x64.AppImage',
        steps: 'Other recent 64-bit Linux distributions. Allow execution in file properties, then open it.'
      }
    ],
    optional: sizeOf('QuireHut-linux-x64-setup.tar.gz')
      ? {
          label: 'Optional graphical setup (.tar.gz)',
          file: 'QuireHut-linux-x64-setup.tar.gz',
          steps: 'Self-contained setup archive for 64-bit Linux with GTK 3 and Python 3 (PyGObject). Extract it and run the installer inside.'
        }
      : null
  }
])

const suggested = ref('')
const selected = ref('')

function choosePlatform(name) {
  selected.value = name
}

onMounted(() => {
  canShare.value = typeof navigator.share === 'function'
  const hash = window.location.hash
  if (hash === '#download-windows') selected.value = 'Windows'
  else if (hash === '#download-macos') selected.value = 'macOS'
  else if (hash === '#download-linux') selected.value = 'Linux'

  const agent = navigator.userAgent
  if (/Android|Mobile|iPhone|iPad|iPod/i.test(agent) || (/Macintosh/.test(agent) && navigator.maxTouchPoints > 1)) {
    suggested.value = 'mobile'
  } else if (/Windows NT/.test(agent)) suggested.value = 'Windows'
  else if (/Macintosh/.test(agent)) suggested.value = 'macOS'
  else if (/Linux/.test(agent)) suggested.value = 'Linux'
})

const highlighted = computed(() => selected.value || (suggested.value !== 'mobile' ? suggested.value : ''))
</script>

<template>
  <div class="downloads">
    <div class="release-bar">
      <div class="release-meta">
        <span class="release-badge">{{ release.tag }}</span>
        <span>Published {{ release.publishedAt }}</span>
        <a :href="release.releaseUrl">Release notes</a>
        <a :href="release.checksumsUrl">SHA-256 checksums</a>
        <a :href="withBase('/download-safety.html')">Download safety</a>
      </div>
      <p v-if="suggested !== 'mobile'">
        Choose your computer below to download the latest published release from GitHub.
        Downloads for {{ release.tag }} are {{ sizeRange }} and include offline PDF, image, OCR, spreadsheet and media tools.
      </p>
    </div>

    <div v-if="suggested === 'mobile'" class="mobile-notice" role="region" aria-label="Desktop app notice">
      <strong>QuireHut runs on Windows, macOS and Linux desktop computers</strong>
      <p>Send this page to your computer when you are ready to install it, or browse the guides and platform requirements right here.</p>
      <div class="mobile-actions">
        <button type="button" class="mobile-btn mobile-btn-primary" @click="copyDownloadPageLink">
          <Icon name="copy" :size="16" />Copy download page link
        </button>
        <button v-if="canShare" type="button" class="mobile-btn" @click="shareDownloadPageLink">
          <Icon name="share" :size="16" />Share link
        </button>
        <a class="mobile-btn" :href="withBase('/tools.html')">Explore features</a>
      </div>
      <p v-if="linkCopyStatus" class="mobile-status" role="status" aria-live="polite">{{ linkCopyStatus }}</p>
    </div>

    <div class="safety-notice" role="note" aria-label="Before you open the installer">
      <strong>Before you open it: installers are not code-signed yet</strong>
      <p>
        Windows and macOS may show an unknown publisher warning the first time you open QuireHut.
        Confirm you downloaded from the official GitHub release, then follow the
        <a :href="withBase('/download-safety.html')">download safety guide</a> or verify the file against
        <a :href="release.checksumsUrl">SHA256SUMS.txt</a>.
      </p>
    </div>

    <nav class="platform-jump" aria-label="Jump to platform">
      <span class="jump-label">Choose your system:</span>
      <a
        v-for="os in platforms"
        :key="os.id"
        :href="'#download-' + os.id"
        :class="{ current: highlighted === os.name }"
        @click="choosePlatform(os.name)"
      >
        {{ os.name }}
        <span v-if="suggested === os.name" class="jump-badge">Detected</span>
      </a>
    </nav>

    <section
      v-for="os in platforms"
      :id="'download-' + os.id"
      :key="os.name"
      :aria-labelledby="'download-heading-' + os.id"
      :class="{ suggested: highlighted === os.name }"
    >
      <div class="platform">
        <svg width="22" height="22" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.6" fill="none" stroke-linejoin="round" aria-hidden="true">
          <path :d="os.icon" />
        </svg>
        <h2 :id="'download-heading-' + os.id" class="platform-name">{{ os.name }}</h2>
        <span class="platform-req">{{ os.requirements }}</span>
        <small v-if="suggested === os.name">Detected on this computer</small>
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
      <p v-if="os.name === 'macOS'" class="platform-footnote">Open the disk image and drag QuireHut to <strong>Applications</strong>. Launch it from there.</p>
    </section>

    <div class="testing-note">
      <p>
        <strong>Testing status:</strong> Linux has had the most hands-on testing so far. Windows and Mac installers passed automated checks. Feedback from those platforms is welcome.
        If something feels wrong or gets blocked, <a :href="feedbackUrl">open an issue</a>, join <a :href="discussionsUrl">GitHub Discussions</a>, or email
        <a class="email-link" :href="`mailto:${supportEmail}`">{{ supportEmail }}</a>
        <button type="button" class="copy-email" :aria-label="`Copy ${supportEmail}`" @click="copyEmail">
          <Icon name="copy" :size="13" />
          <span aria-live="polite">{{ copyStatus || 'Copy' }}</span>
        </button>
        (no GitHub account needed; use made-up example files only, never private documents).
      </p>
    </div>
  </div>
</template>

<style scoped>
.release-bar {
  margin: 0 0 14px;
  padding: 16px 18px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 16px;
  background: var(--vp-c-bg-soft);
  color: var(--vp-c-text-2);
  font-size: 14px;
}
.release-bar p { margin: 8px 0 0; line-height: 1.55 }
.release-meta { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 14px; font-weight: 600; color: var(--vp-c-text-1) }
.release-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 10px;
  border-radius: 999px;
  background: var(--vp-c-brand-3);
  color: #fff;
  font-size: 13px;
  font-weight: 700;
}
.dark .release-badge {
  background: var(--q-mint);
  color: var(--q-ink);
}
.release-meta a { color: var(--vp-c-brand-1); text-decoration: underline; text-underline-offset: 2px }

.mobile-notice {
  margin: 0 0 16px;
  padding: 18px;
  border: 1px solid var(--vp-c-brand-1);
  border-radius: 16px;
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-text-1);
}
.mobile-notice strong { display: block; font-size: 15.5px; line-height: 1.35 }
.mobile-notice p { margin: 6px 0 0; font-size: 14px; line-height: 1.55; color: var(--vp-c-text-2) }
.mobile-actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 12px }
.mobile-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  min-height: 44px;
  padding: 0 16px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 999px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 14px;
  font-weight: 650;
  text-decoration: none;
  cursor: pointer;
}
.mobile-btn:hover { border-color: var(--vp-c-brand-1); color: var(--vp-c-brand-1) }
.mobile-btn-primary {
  border-color: var(--vp-c-brand-3);
  background: var(--vp-c-brand-3);
  color: #fff;
}
.mobile-btn-primary:hover { background: #11704a; color: #fff }
.dark .mobile-btn-primary { background: var(--q-mint); border-color: var(--q-mint); color: var(--q-ink) }
.dark .mobile-btn-primary:hover { background: #86e8b0; color: var(--q-ink) }
.mobile-status { margin-top: 10px !important; font-size: 13px !important; font-weight: 600; color: var(--vp-c-brand-1) !important; overflow-wrap: anywhere }

.safety-notice {
  margin: 0 0 16px;
  padding: 16px 18px;
  border: 1px solid color-mix(in srgb, var(--q-amber) 55%, var(--vp-c-divider));
  border-left: 4px solid var(--q-amber);
  border-radius: 14px;
  background: color-mix(in srgb, var(--q-amber) 8%, var(--vp-c-bg));
  color: var(--vp-c-text-1);
  font-size: 14px;
}
.safety-notice strong { display: block; margin-bottom: 4px; color: var(--q-amber-deep) }
.safety-notice p { margin: 0; line-height: 1.55; color: var(--vp-c-text-2) }
.safety-notice a { color: var(--vp-c-brand-1); font-weight: 600; text-decoration: underline; text-underline-offset: 2px }

.platform-jump {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin: 0 0 14px;
  font-size: 13.5px;
}
.jump-label { color: var(--vp-c-text-2); font-weight: 600 }
.platform-jump a {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 40px;
  padding: 0 15px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 999px;
  background: var(--vp-c-bg-soft);
  color: var(--vp-c-text-1);
  font-weight: 600;
  text-decoration: none;
}
.platform-jump a:hover,
.platform-jump a.current {
  border-color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
  color: var(--vp-c-brand-1);
}
.platform-jump a:focus-visible { outline: 3px solid var(--vp-c-brand-1); outline-offset: 2px }
.jump-badge {
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--vp-c-brand-1);
  color: #fff;
  font-size: 11px;
  font-weight: 700;
}
.dark .jump-badge { color: #0e1626 }

.downloads section {
  scroll-margin-top: 88px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 18px;
  padding: 20px;
  margin: 14px 0;
  color: var(--vp-c-text-2);
  font-size: 14px;
  background: var(--vp-c-bg);
}
.downloads section.suggested { border-color: var(--vp-c-brand-1); background: var(--vp-c-brand-soft) }
.downloads section p { line-height: 1.55; margin: 8px 0 0 }
.platform { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px }
.platform svg { flex: none; color: var(--vp-c-brand-1) }
.downloads .platform-name {
  margin: 0 !important;
  padding: 0 !important;
  border: 0 !important;
  font-size: 19px !important;
  font-weight: 700;
  line-height: 1.25 !important;
  letter-spacing: -0.015em;
  color: var(--vp-c-text-1);
}
.platform-req { font-size: 13.5px; color: var(--vp-c-text-2) }
.platform small {
  margin-left: auto;
  padding: 2px 10px;
  border-radius: 999px;
  background: var(--vp-c-bg);
  border: 1px solid var(--vp-c-brand-1);
  font-size: 12px;
  font-weight: 650;
  color: var(--vp-c-brand-1);
}
.platform-note { color: var(--vp-c-text-2) }
.options { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 240px), 1fr)); gap: 14px; margin-top: 14px }
.option-card { display: flex; flex-direction: column }
.options a {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: 6px 8px;
  padding: 10px 16px;
  min-height: 46px;
  background: var(--vp-c-brand-3);
  color: #fff;
  border-radius: 999px;
  font-weight: 650;
  line-height: 1.35;
  text-align: center;
  text-decoration: none;
}
.options a:hover { color: #fff; background: #0a4c2d; text-decoration: underline }
.dark .options a { background: var(--q-mint); color: var(--q-ink) }
.dark .options a:hover { color: var(--q-ink); background: #86e8b0 }
.options a:focus-visible, .optional-link:focus-visible { outline: 2px solid var(--vp-c-brand-1); outline-offset: 2px }
.options svg { flex: none }
.size {
  padding: 2px 8px;
  border-radius: 999px;
  background: #ffffff2e;
  font-size: 12.5px;
  font-weight: 700;
  white-space: nowrap;
}
.dark .size { background: #0e162624 }
.filename { display: block; font-family: var(--vp-font-family-mono); font-size: 12.5px; margin-top: 6px; padding: 0; background: transparent; color: var(--vp-c-text-2); overflow-wrap: anywhere; text-align: center }

.optional-option {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px 16px;
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px dashed var(--vp-c-divider);
}
.optional-copy { flex: 1 1 260px }
.optional-copy strong { color: var(--vp-c-text-1); font-size: 14px }
.optional-copy p { margin: 4px 0 0; font-size: 13.5px }
.optional-filename { text-align: left; margin-top: 4px }
.optional-link {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 44px;
  padding: 8px 16px;
  border: 1px solid var(--vp-c-brand-1);
  border-radius: 999px;
  color: var(--vp-c-brand-1);
  font-weight: 650;
  font-size: 13.5px;
  text-decoration: none;
  text-align: center;
}
.optional-link:hover { background: var(--vp-c-brand-soft); text-decoration: underline }

.testing-note {
  margin: 16px 0 0;
  padding: 14px 16px;
  border-radius: 14px;
  border: 1px solid var(--vp-c-divider);
  background: var(--vp-c-bg-soft);
  color: var(--vp-c-text-2);
  font-size: 13.5px;
  line-height: 1.55;
}
.testing-note p { margin: 0 }
.testing-note strong { color: var(--vp-c-text-1) }
.testing-note a { color: var(--vp-c-brand-1); font-weight: 600; text-decoration: underline; text-underline-offset: 2px }
.email-link { user-select: all }
.copy-email {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-height: 36px;
  margin: 0 4px 0 6px;
  padding: 0 12px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 999px;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 12.5px;
  font-weight: 600;
  line-height: 1;
  vertical-align: middle;
  cursor: pointer;
}
.copy-email:hover { border-color: var(--vp-c-brand-1); background: var(--vp-c-brand-soft) }
.copy-email:focus-visible { outline: 2px solid var(--vp-c-brand-1); outline-offset: 2px }

@media (max-width: 640px) {
  .downloads section { padding: 16px }
  .platform small { margin-left: 0 }
  .optional-link,
  .mobile-btn { width: 100% }
}
</style>
