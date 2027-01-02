<script setup>
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { withBase } from 'vitepress'
import HeroScene from './HeroScene.vue'
import Icon from './Icon.vue'
import { CURRENT_RELEASE, isInRelease } from './catalog.js'
import { setStill, still } from './motion.js'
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

import imageStudio from '../../screenshots/image-studio.webp'
import videoStudio from '../../screenshots/video-studio.webp'
import audioStudio from '../../screenshots/audio-studio.webp'

const studios = isInRelease('1.10.0') ? [
  ['image-studio', 'Image Studio', 'image', '/guides/images-scans.html#image-studio', imageStudio, 'Adjust light and colour, arrange layers and compare the result.'],
  ['video-studio', 'Video Studio', 'media', '/guides/media-capture.html#video-studio', videoStudio, 'Trim on the timeline and choose a frame for a phone or a wide screen.'],
  ['audio-studio', 'Audio Studio', 'wave', '/guides/media-capture.html#audio-studio', audioStudio, 'Loop a range, review pauses and adjust voice levels.']
] : []

const DOWNLOAD_URL = 'https://quirehut.golamsorwar.com/start.html'

const tools = [
  ['pdf', 'PDF Studio', 'pdf', '/guides/pdfs.html'],
  ['data', 'Spreadsheets', 'table', '/guides/spreadsheets.html'],
  ['docs', 'Documents', 'text', '/guides/documents.html'],
  ['notes', 'Notes', 'book', '/guides/notes.html'],
  ...studios,
  ['images', studios.length ? 'Compare photos' : 'Images', 'image', '/guides/images-scans.html#resize-an-image'],
  ['dev', 'Developer', 'code', '/developer-tools.html']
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
  ['globe', 'Works offline by default', 'Tools work without the internet unless connecting is their purpose. Nothing connects until you ask or turn it on.'],
  ['shield', 'Originals stay safe', 'Results are saved as a copy unless you choose Replace.'],
  ['help', 'Honest about limits', 'QuireHut tells you what it can’t do and what a result could not keep.'],
  ['code', 'Free & open source', 'No subscription and no limit on use. Anyone can read the code.']
]

const tasks = [
  ['PDF Studio', 'Compress, merge, split or convert PDFs. Edit text, fill forms and remove private details.', '/guides/pdfs.html', 'pdf'],
  ['Spreadsheet Studio', 'Edit Excel workbooks with formulas and charts, or compare two lists.', '/guides/spreadsheets.html', 'table'],
  ['Document Studio & Notes', 'Write in Word copies page by page, make letters from a list, and keep notes with reminders.', '/guides/documents.html', 'text'],
  ['Pictures, scans & OCR', 'Search inside scans in 60 languages, resize ID photos and remove backgrounds.', '/guides/images-scans.html', 'scan'],
  ['Video, audio & capture', 'Take screenshots, record your screen, cut or convert video, and add subtitles.', '/guides/media-capture.html', 'media'],
  ['Computer Care & files', 'See what fills your disk, find copies, rename many files at once and repeat jobs.', '/guides/computer-care.html', 'gauge']
]

const journey = [
  ['pdf', 'Open', 'report.pdf'],
  ['pen', 'Edit', 'on this computer'],
  ['disk', 'Save a copy', 'report-edited.pdf']
]
const contacts = [
  ['Documents, spreadsheets & notes', 'On your computer'],
  ['Account or sign-in', 'Not needed'],
  ['Update checks', 'Only when you ask or turn them on'],
  ['Tools that connect', 'Say so before they do']
]
const devLinks = [
  ['layers', 'Developer Tools', 'JSON Studio, Email Sandbox, API Studio, QR labels & more', '/developer-tools.html'],
  ['terminal', 'Command line', 'Script batches, local test mail and API suites with quirehut-cli', '/cli.html'],
  ['code', 'Architecture', 'How the Rust engines and isolated workers fit together', '/architecture.html'],
  ['shield', 'Security model', 'Safeguards, platform differences and private reporting', '/security.html']
]
const help = [
  ['book', 'Complete user manual', 'Every studio and setting in detail', '/help.html'],
  ['layers', 'What’s new', 'What each version brought', '/whats-new.html'],
  ['keys', 'Keyboard shortcuts', 'Work faster from the keyboard', '/shortcuts.html'],
  ['help', 'Troubleshooting', 'Fix installer warnings and file issues', '/troubleshooting.html']
]
</script>

<template>
  <main class="welcome">
    <section class="q-hero" aria-labelledby="welcome">
      <HeroScene />
      <button type="button" class="q-motion" :aria-label="still ? 'Play motion' : 'Pause motion'" :title="still ? 'Play motion' : 'Pause motion'" @click="setStill(!still)">
        <Icon :name="still ? 'play' : 'pause'" :size="18" />
      </button>
      <div class="q-wrap">
        <a class="q-hero-badge" :href="withBase('/whats-new.html')">
          <span class="q-hero-ver">{{ CURRENT_RELEASE }}</span>
          <span>Windows, macOS &amp; Linux</span>
          <Icon name="arrow" :size="14" />
        </a>
        <h1 id="welcome">One free app<br><em>for everyday files</em></h1>
        <p class="q-lead">Edit PDFs, shrink photos, compare spreadsheets and trim videos in one free app for Windows, Mac and Linux.</p>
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
            <a class="q-window" :href="pdf" target="_blank" rel="noopener" aria-label="Enlarge the PDF Studio screenshot">
              <img :src="pdf" alt="PDF Studio with page thumbnails, a document, task shortcuts and Save copy" width="1440" height="900" fetchpriority="high">
            </a>
            <p class="q-note q-note-a"><strong>Choose a task</strong>Compress, merge, split or convert</p>
            <p class="q-note q-note-b"><strong>Check the pages</strong>Review the order and layout</p>
            <p class="q-note q-note-c"><strong>Save a copy</strong>Keep the original for later</p>
          </div>

          <div id="scene-data" class="q-scene q-scene-pdf" :class="{ on: current === 'data' }" :inert="current !== 'data' ? '' : undefined" role="tabpanel" aria-labelledby="tab-data">
            <a class="q-window" :href="spreadsheet" target="_blank" rel="noopener" aria-label="Enlarge the Spreadsheet Studio screenshot">
              <img :src="spreadsheet" alt="A garden budget workbook with totals, formulas and a chart in Spreadsheet Studio" width="2560" height="1600" loading="lazy" decoding="async">
            </a>
            <p class="q-note q-note-a"><strong>Formulas &amp; charts</strong>Edit multi-sheet Excel workbooks</p>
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

          <div v-for="[id, name, , , shot, description] in studios" :id="'scene-' + id" :key="id" class="q-scene q-scene-pdf" :class="{ on: current === id }" :inert="current !== id ? '' : undefined" role="tabpanel" :aria-labelledby="'tab-' + id">
            <a class="q-window" :href="shot" target="_blank" rel="noopener" :aria-label="'Enlarge the ' + name + ' screenshot'">
              <img :src="shot" :alt="name + '. ' + description" width="1536" height="960" loading="lazy" decoding="async">
            </a>
            <p class="q-note q-note-b"><strong>{{ name }}</strong>{{ description }}</p>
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
              <img :src="jsonShot" alt="Developer Tools showing JSON Studio formatting an order beside the list of developer tools" width="2560" height="1600" loading="lazy" decoding="async">
            </a>
            <p class="q-note q-note-a"><strong>Tools for developers</strong>JSON Studio, Email Sandbox, API Studio, QR labels &amp; more</p>
            <p class="q-note q-note-b"><strong>Masked by default</strong>Secrets stay hidden in copied logs, HAR and .env diffs</p>
          </div>
        </div>
        <p class="q-guide-link">
          <a v-for="[id, name, , anchor] in tools" v-show="current === id" :key="id" :href="withBase(anchor)">Open the {{ name }} guide<Icon name="arrow" :size="16" /></a>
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
          <h2 id="what-would-you-like-to-do">What would you like to do?</h2>
          <p class="q-sub">Choose what you want to do. Each guide shows the steps and the limits.</p>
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
          <h2 id="your-files-stay-on-your-computer">What happens to your files</h2>
          <p>Open a file, change it and save a copy. Your files stay on your computer unless you choose to send them. Tools that connect say so before they do.</p>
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
            <h2 id="for-developers">For developers and IT</h2>
            <p class="q-sub">Developer Tools, a command line and open source code.</p>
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
