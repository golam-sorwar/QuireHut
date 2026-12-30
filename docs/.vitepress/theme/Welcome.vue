<script setup>
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { withBase } from 'vitepress'
import HeroScene from './HeroScene.vue'
import Icon from './Icon.vue'
import { CURRENT_RELEASE, isInCurrentRelease } from './catalog.js'
import pdf from '../../screenshots/show-pdf.webp'
import spreadsheet from '../../screenshots/spreadsheet-studio.webp'
import documentShot from '../../screenshots/document-studio.webp'
import notesShot from '../../screenshots/notes.webp'
import jsonShot from '../../screenshots/json-studio.png'
import before from '../../screenshots/images-before.jpg'
import after from '../../screenshots/images-after.jpg'
import banner from '../../screenshots/images-banner.jpg'
import square from '../../screenshots/images-square.jpg'
import portrait from '../../screenshots/images-portrait.jpg'

const DOWNLOAD_URL = 'https://quirehut.golamsorwar.com/start.html'
const has130 = isInCurrentRelease('1.3.0')

const tools = [
  ['pdf', 'PDF editor', 'pdf', '/guides/pdfs.html#edit-a-pdf'],
  ['data', 'Spreadsheets', 'table', '/guides/spreadsheets.html'],
  ['docs', 'Documents', 'text', '/guides/documents.html'],
  ['notes', 'Notes', 'book', '/guides/notes.html'],
  ['images', 'Images', 'image', '/guides/images-scans.html#resize-an-image'],
  ['dev', 'Developer Tools', 'code', '/developer-tools.html']
]
const current = ref('pdf')
const controls = ref()
const split = ref(50)
const isPhone = ref(false)
const copyState = ref('')
let copyTimer

function select(event) {
  const index = tools.findIndex(([id]) => id === current.value)
  const next = {
    ArrowRight: (index + 1) % tools.length,
    ArrowLeft: (index + tools.length - 1) % tools.length,
    Home: 0,
    End: tools.length - 1
  }[event.key]
  if (next === undefined) return
  event.preventDefault()
  current.value = tools[next][0]
  controls.value.children[next].focus()
}

async function copyDesktopLink() {
  clearTimeout(copyTimer)
  try {
    await navigator.clipboard.writeText(DOWNLOAD_URL)
    copyState.value = 'Download link copied'
  } catch {
    copyState.value = `Copy: ${DOWNLOAD_URL}`
  }
  copyTimer = setTimeout(() => {
    copyState.value = ''
  }, 3500)
}

onMounted(() => {
  const ua = navigator.userAgent
  isPhone.value = /Android|Mobile|iPhone|iPad|iPod/i.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)
})
onBeforeUnmount(() => clearTimeout(copyTimer))

const outputs = [
  [banner, 'Web banner', '1200 × 630', '31 KB', 1200, 630],
  [square, 'Form upload', '600 × 600', '14 KB', 600, 600],
  [portrait, 'Portrait', '480 × 600', '11 KB', 480, 600]
]

const promises = [
  ['globe', 'Works offline', 'Documents, spreadsheets, notes and media stay on your computer with no account.'],
  ['shield', 'Originals stay safe', 'Results save as new copies unless you explicitly choose Replace.'],
  ['help', 'Honest warnings', 'Tells you upfront if a format or limit cannot preserve everything.'],
  ['code', 'Free & open source', 'Apache 2.0 licence. No subscriptions, cloud lock-in or usage quotas.']
]

const tasks = [
  ['PDFs, forms & redaction', 'Edit text in place, compress to 500 KB, redact permanently, fill forms and convert Office files.', '/guides/pdfs.html', 'pdf'],
  ['Spreadsheet Studio', 'Edit Excel workbooks, write formulas and charts, or compare two spreadsheets offline.', '/guides/spreadsheets.html', 'table'],
  ['Document Studio & Notes', 'Edit Word copies in page view with mail-merge letters, and keep local Markdown notes & reminders.', '/guides/documents.html', 'text'],
  ['Pictures, scans & OCR', 'Make scans searchable in 60 bundled languages, resize ID photos and remove backgrounds.', '/guides/images-scans.html', 'scan'],
  ['Video, audio & capture', 'Take screenshots, record your screen, trim or convert video, manage subtitles and extract audio.', '/guides/media-capture.html', 'media'],
  ['Computer Care & files', 'Map disk space and duplicates with Safety Net recovery, bulk rename and run batch recipes.', '/guides/computer-care.html', 'gauge']
]

const journey = [
  ['pdf', 'Open', 'report.pdf'],
  ['pen', 'Edit', 'on this computer'],
  ['disk', 'Save a copy', 'report-edited.pdf']
]
const contacts = [
  ['Documents, spreadsheets & notes', 'Local on your computer'],
  ['Account or sign-in', 'Not needed'],
  ['Update checks', 'Off until you turn them on'],
  ['Optional network features', 'Off until you explicitly opt in']
]
const devLinks = [
  ['layers', 'Developer Tools', 'JSON Studio, Email Sandbox, API Studio, QR labels & more', '/developer-tools.html'],
  ['terminal', 'Command line', 'Script batches, local test mail and API suites with quirehut-cli', '/cli.html'],
  ['code', 'Architecture', 'How the Rust engines and isolated workers fit together', '/architecture.html'],
  ['shield', 'Security model', 'Safeguards, platform differences and private reporting', '/security.html']
]
const help = [
  ['book', 'Complete user manual', 'Every studio and setting in detail', '/help.html'],
  ['layers', 'What’s new', 'Published download and latest studios', '/whats-new.html'],
  ['keys', 'Keyboard shortcuts', 'Work faster from the keyboard', '/shortcuts.html'],
  ['help', 'Troubleshooting', 'Fix installer warnings and file issues', '/troubleshooting.html']
]
</script>

<template>
  <main class="welcome">
    <section class="q-hero" aria-labelledby="welcome">
      <HeroScene />
      <div class="q-wrap">
        <a class="q-hero-badge" :href="withBase('/whats-new.html')">
          <span class="q-hero-ver">{{ CURRENT_RELEASE }}</span>
          <span>Windows, macOS &amp; Linux</span>
          <Icon name="arrow" :size="14" />
        </a>
        <h1 id="welcome">Private desktop suite<br>for <em>everyday work</em></h1>
        <p class="q-lead">Edit PDFs, spreadsheets, Word documents, notes, photos, video and disk space offline — free and open source, without an account.</p>
        <div class="q-actions">
          <a class="q-button q-button-main" :href="withBase('/start.html')"><Icon name="download" :size="18" />Download QuireHut</a>
          <a class="q-button q-button-ghost" :href="withBase('/tools.html')">Explore features<Icon name="arrow" :size="18" /></a>
        </div>
        <div v-if="isPhone" class="q-phone-bar">
          <span>Desktop app for Windows, macOS &amp; Linux.</span>
          <button type="button" class="q-phone-copy" @click="copyDesktopLink">
            <Icon name="copy" :size="15" />
            <span role="status" aria-live="polite">{{ copyState || 'Copy download link' }}</span>
          </button>
        </div>

        <div ref="controls" class="q-tabs" role="tablist" aria-label="See each studio at work" @keydown="select">
          <button
            v-for="[id, name, icon] in tools"
            :id="'tab-' + id"
            :key="id"
            type="button"
            role="tab"
            :aria-selected="current === id"
            :aria-controls="'scene-' + id"
            :tabindex="current === id ? 0 : -1"
            @click="current = id"
          ><Icon :name="icon" :size="17" /><span>{{ name }}</span></button>
        </div>

        <div class="q-stage">
          <div id="scene-pdf" class="q-scene q-scene-pdf" :class="{ on: current === 'pdf' }" :inert="current !== 'pdf' ? '' : undefined" role="tabpanel" aria-labelledby="tab-pdf">
            <a class="q-window" :href="pdf" target="_blank" rel="noopener" aria-label="Enlarge the PDF editor screenshot">
              <img :src="pdf" alt="A report open in the PDF editor: page thumbnails, a paragraph being rewritten above a table, and font settings" width="2880" height="1800" fetchpriority="high">
            </a>
            <p class="q-note q-note-a"><strong>Type into the page</strong>Rewrite a paragraph where it stands</p>
            <p class="q-note q-note-b"><strong>Keep the look</strong>Set font, size, colour and spacing</p>
            <p class="q-note q-note-c"><strong>Manage pages</strong>Reorder, rotate, insert or delete</p>
          </div>

          <div id="scene-data" class="q-scene q-scene-pdf" :class="{ on: current === 'data' }" :inert="current !== 'data' ? '' : undefined" role="tabpanel" aria-labelledby="tab-data">
            <a class="q-window" :href="spreadsheet" target="_blank" rel="noopener" aria-label="Enlarge the Spreadsheet Studio screenshot">
              <img :src="spreadsheet" alt="A garden budget workbook with totals, formulas and a chart in Spreadsheet Studio" width="2560" height="1600" loading="lazy" decoding="async">
            </a>
            <p class="q-note q-note-a"><strong>Formulas &amp; charts</strong>Edit multi-sheet Excel workbooks offline</p>
            <p class="q-note q-note-b"><strong>Compare tables</strong>Spot missing payments and changed rows</p>
          </div>

          <div id="scene-docs" class="q-scene q-scene-pdf" :class="{ on: current === 'docs' }" :inert="current !== 'docs' ? '' : undefined" role="tabpanel" aria-labelledby="tab-docs">
            <a class="q-window" :href="documentShot" target="_blank" rel="noopener" aria-label="Enlarge the Document Studio screenshot">
              <img :src="documentShot" alt="A garden report with a table and a numbered list on a page in Document Studio" width="2560" height="1600" loading="lazy" decoding="async">
            </a>
            <p class="q-note q-note-a"><strong>Real page view</strong>Margins, headers, contents list and PDF preview</p>
            <p class="q-note q-note-b"><strong>Word copies</strong>Tracked suggestions and mail-merge letters</p>
          </div>

          <div id="scene-notes" class="q-scene q-scene-pdf" :class="{ on: current === 'notes' }" :inert="current !== 'notes' ? '' : undefined" role="tabpanel" aria-labelledby="tab-notes">
            <a class="q-window" :href="notesShot" target="_blank" rel="noopener" aria-label="Enlarge the Notes and Reminders screenshot">
              <img :src="notesShot" alt="A garden plan with ticked tasks and a table beside the list of notes in Notes and Reminders" width="2560" height="1600" loading="lazy" decoding="async">
            </a>
            <p class="q-note q-note-a"><strong>Plain local files</strong>Markdown notes stored in your chosen folder</p>
            <p class="q-note q-note-b"><strong>Tasks &amp; links</strong>Reminders that jump back to PDF pages or cells</p>
          </div>

          <div id="scene-images" class="q-scene q-scene-images" :class="{ on: current === 'images' }" :inert="current !== 'images' ? '' : undefined" role="tabpanel" aria-labelledby="tab-images">
            <div class="q-panel-box">
              <div class="q-compare-wrap">
                <div class="q-compare" :style="{ '--split': split + '%' }">
                  <img :src="after" alt="Part of a sample landscape after compression to 97 KB" width="1200" height="750" loading="lazy" decoding="async">
                  <img class="q-before" :src="before" alt="The same part of the 2.8 MB original" width="1200" height="750" loading="lazy" decoding="async">
                  <span class="q-tag q-tag-left">Original <b>2.8 MB</b></span>
                  <span class="q-tag q-tag-right">Compressed <b>97 KB</b></span>
                  <span class="q-handle" aria-hidden="true"></span>
                  <input v-model="split" type="range" min="0" max="100" aria-label="Compare the original with the compressed picture">
                </div>
                <div class="q-compare-presets" role="group" aria-label="Quick comparison positions">
                  <button type="button" :aria-pressed="Number(split) === 100" @click="split = 100">Show original</button>
                  <button type="button" :aria-pressed="Number(split) === 50" @click="split = 50">50 / 50</button>
                  <button type="button" :aria-pressed="Number(split) === 0" @click="split = 0">Show compressed</button>
                </div>
              </div>
              <div class="q-outputs">
                <p><strong>One photo, every size you’re asked for</strong>Exact pixels or a file size limit, for one picture or a whole batch.</p>
                <figure v-for="[src, name, pixels, size, width, height] in outputs" :key="name">
                  <span><img :src="src" alt="" :width="width" :height="height" loading="lazy" decoding="async"></span>
                  <figcaption><strong>{{ name }}</strong>{{ pixels }}</figcaption>
                  <b>{{ size }}</b>
                </figure>
              </div>
            </div>
          </div>

          <div id="scene-dev" class="q-scene q-scene-pdf" :class="{ on: current === 'dev' }" :inert="current !== 'dev' ? '' : undefined" role="tabpanel" aria-labelledby="tab-dev">
            <a class="q-window" :href="jsonShot" target="_blank" rel="noopener" aria-label="Enlarge the Developer Tools screenshot">
              <img :src="jsonShot" alt="Developer Tools showing JSON Studio formatting an order beside the nine local developer utilities" width="2560" height="1600" loading="lazy" decoding="async">
            </a>
            <p class="q-note q-note-a"><strong>Nine local utilities</strong>JSON Studio, Email Sandbox, API Studio, QR labels &amp; more</p>
            <p class="q-note q-note-b"><strong>Masked by default</strong>Secrets stay hidden in copied logs, HAR and .env diffs</p>
          </div>
        </div>
        <p class="q-guide-link">
          <a v-for="[id, name, , anchor] in tools" v-show="current === id" :key="id" :href="withBase(anchor)">Read the {{ name }} guide<Icon name="arrow" :size="16" /></a>
          <span v-if="!has130 && ['data', 'docs', 'notes', 'dev'].includes(current)" class="q-avail-hint">
            · Some new studios require 1.3.0 (<a :href="withBase('/whats-new.html')">see release status</a>)
          </span>
        </p>
      </div>
    </section>

    <ul class="q-promises q-wrap" aria-label="What you can count on">
      <li v-for="[icon, title, detail] in promises" :key="title">
        <span class="q-mark"><Icon :name="icon" :size="20" /></span>
        <div>
          <strong>{{ title }}</strong>
          <p>{{ detail }}</p>
        </div>
      </li>
    </ul>

    <section class="q-section q-wrap" aria-labelledby="what-would-you-like-to-do">
      <div class="q-section-bar">
        <div>
          <h2 id="what-would-you-like-to-do">Everything in one desktop suite</h2>
          <p class="q-sub">Focused guides with real workflows, platform notes and clear limits.</p>
        </div>
        <a class="q-more" :href="withBase('/tools.html')">Search all features <span aria-hidden="true">→</span></a>
      </div>
      <div class="q-bento q-bento-compact">
        <a v-for="[title, detail, link, icon] in tasks" :key="link" :href="withBase(link)">
          <span class="q-mark"><Icon :name="icon" :size="20" /></span>
          <strong>{{ title }}</strong>
          <span>{{ detail }}</span>
        </a>
      </div>
    </section>

    <section class="q-wrap q-private-wrap" aria-labelledby="your-files-stay-on-your-computer">
      <div class="q-private">
        <div>
          <h2 id="your-files-stay-on-your-computer">Your files stay on your computer</h2>
          <p>Work on PDFs, spreadsheets, Word documents, notes, photos and media locally without creating an account or uploading your files.</p>
          <div class="q-actions">
            <a class="q-button" :href="withBase('/start.html')"><Icon name="download" />Download and install</a>
            <a class="q-button q-button-plain" :href="withBase('/privacy.html')">Privacy and storage</a>
          </div>
          <a class="q-honest" :href="withBase('/limitations.html')">What it can’t do yet <span aria-hidden="true">→</span></a>
        </div>
        <div class="q-home">
          <p class="q-home-name"><Icon name="lock" :size="18" />Your computer</p>
          <ol>
            <li v-for="[icon, name, file] in journey" :key="name"><span class="q-mark"><Icon :name="icon" :size="18" /></span><strong>{{ name }}</strong><span>{{ file }}</span></li>
          </ol>
          <dl>
            <div v-for="[name, value] in contacts" :key="name"><dt>{{ name }}</dt><dd>{{ value }}</dd></div>
          </dl>
        </div>
      </div>
    </section>

    <section class="q-wrap q-answers" aria-labelledby="frequently-asked-questions">
      <Content class="vp-doc q-faq" />
      <aside aria-labelledby="more-help">
        <h2 id="more-help">More help</h2>
        <ul>
          <li v-for="[icon, name, text, link] in help" :key="name">
            <a :href="withBase(link)"><Icon :name="icon" :size="19" /><span><strong>{{ name }}</strong><small>{{ text }}</small></span></a>
          </li>
        </ul>
      </aside>
    </section>

    <section class="q-dev-compact" aria-labelledby="for-developers">
      <div class="q-wrap">
        <div class="q-section-bar">
          <div>
            <h2 id="for-developers">Built for developers &amp; IT too</h2>
            <p class="q-sub">Nine local Developer Tools plus command-line automation and open-source Rust engines.</p>
          </div>
          <a class="q-more" :href="withBase('/developers.html')">Developer overview <span aria-hidden="true">→</span></a>
        </div>
        <ul class="q-dev-links">
          <li v-for="[icon, name, text, link] in devLinks" :key="name">
            <a :href="withBase(link)"><Icon :name="icon" :size="19" /><strong>{{ name }}</strong><span>{{ text }}</span></a>
          </li>
        </ul>
      </div>
    </section>
  </main>
</template>
