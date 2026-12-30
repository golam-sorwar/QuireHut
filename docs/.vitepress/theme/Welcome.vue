<script setup>
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { withBase } from 'vitepress'
import HeroScene from './HeroScene.vue'
import Icon from './Icon.vue'
import release from '../release-assets.json'
import pdf from '../../screenshots/show-pdf.webp'
import video from '../../screenshots/show-video.webp'
import mail from '../../screenshots/email-sandbox.png'
import before from '../../screenshots/images-before.jpg'
import after from '../../screenshots/images-after.jpg'
import banner from '../../screenshots/images-banner.jpg'
import square from '../../screenshots/images-square.jpg'
import portrait from '../../screenshots/images-portrait.jpg'

const DOWNLOAD_URL = 'https://quirehut.golamsorwar.com/start.html'

const tools = [
  ['pdf', 'PDF editor', 'pdf', '/guides/pdfs.html#edit-a-pdf'],
  ['images', 'Images', 'image', '/guides/images-scans.html#resize-an-image'],
  ['data', 'Data Studio', 'table', '/guides/spreadsheets.html#compare-spreadsheets-offline'],
  ['video', 'Video & audio', 'media', '/guides/media-capture.html#convert-video-or-extract-audio'],
  ['email', 'Email Sandbox', 'mail', '/developer-tools.html#email-sandbox']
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
const rows = [
  ['same', 'INV-2042', 'Bramble & Co', '589.25', '589.25', 'Match'],
  ['changed', 'INV-2043', 'Cedar Works', '998.50', '953.50', '−45.00'],
  ['missing', 'INV-2045', 'Elm Studio', '1817.00', '', 'Not paid'],
  ['changed', 'INV-2050', 'Juniper Labs', '1477.50', '1490.00', '+12.50'],
  ['missing', 'INV-2058', 'Rowan Cycles', '2365.75', '', 'Not paid'],
  ['extra', 'INV-2090', 'Zinnia Events', '', '640.00', 'No order']
]
const videoTools = [
  ['Convert and compress', 'Change format or fit a size'],
  ['Cut and split', 'Remove ranges, divide by chapters'],
  ['Join clips', 'Put videos or songs together'],
  ['Add or extract sound', 'Music, speech or the soundtrack'],
  ['Subtitles', 'Draw, add, move or save'],
  ['Record your screen', 'With sound where supported']
]

const promises = [
  ['globe', 'Works offline', 'File tools run locally on your computer with no account.'],
  ['shield', 'Originals stay safe', 'Results save as new copies unless you choose Replace.'],
  ['help', 'Honest warnings', 'Tells you upfront if a format or limit cannot keep everything.'],
  ['code', 'Free & open source', 'Apache 2.0 licence. No subscriptions or quotas.']
]

const tasks = [
  ['Compress a PDF to 500 KB', 'Hit strict upload limits and check small print at 200% zoom.', '/guides/pdfs.html#compress-a-pdf-to-500-kb', 'pdf'],
  ['Compare two spreadsheets', 'Match orders against payments in Data Studio and export exceptions.', '/guides/spreadsheets.html#compare-spreadsheets-offline', 'table'],
  ['Make a scan searchable', 'Run offline OCR in 60 bundled languages and straighten phone photos.', '/guides/images-scans.html#make-a-scan-searchable', 'scan'],
  ['Redact or sign a PDF', 'Permanently remove sensitive text, fill forms or sign with a certificate.', '/guides/pdfs.html#redact-a-pdf', 'sign'],
  ['Cut video & extract audio', 'Trim clips, convert formats, manage subtitles or record your screen.', '/guides/media-capture.html#convert-video-or-extract-audio', 'media'],
  ['Map storage & clean caches', 'Find hidden space and duplicate files with reversible Safety Net recovery.', '/guides/computer-care.html', 'gauge']
]

const journey = [
  ['pdf', 'Open', 'report.pdf'],
  ['pen', 'Edit', 'on this computer'],
  ['disk', 'Save a copy', 'report-edited.pdf']
]
const contacts = [
  ['Document & file processing', 'Local on your computer'],
  ['Account or sign-in', 'Not needed'],
  ['Update checks', 'Off until you turn them on'],
  ['Background downloads', 'Off until you turn them on']
]
const devLinks = [
  ['layers', 'Developer Tools', 'JSON Studio, Email Sandbox, QR labels & more', '/developer-tools.html'],
  ['terminal', 'Command line', 'Script batches and local test mail with quirehut-cli', '/cli.html'],
  ['code', 'Architecture', 'How the Rust engines and isolated workers fit together', '/architecture.html'],
  ['shield', 'Security model', 'Safeguards, platform differences and private reporting', '/security.html']
]
const help = [
  ['book', 'Complete user manual', 'Every tool, setting by setting', '/help.html'],
  ['layers', 'What’s new', 'Current release and upcoming 1.3.0 preview', '/whats-new.html'],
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
          <span class="q-hero-ver">{{ release.tag }}</span>
          <span>Windows, macOS &amp; Linux</span>
          <Icon name="arrow" :size="14" />
        </a>
        <h1 id="welcome">Private desktop tools<br>for <em>everyday files</em></h1>
        <p class="q-lead">Edit PDFs, resize photos, compare spreadsheets, trim video and check disk space offline — free and open source, without an account.</p>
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

        <div ref="controls" class="q-tabs" role="tablist" aria-label="See each tool at work" @keydown="select">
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

          <div id="scene-data" class="q-scene q-scene-data" :class="{ on: current === 'data' }" :inert="current !== 'data' ? '' : undefined" role="tabpanel" aria-labelledby="tab-data">
            <div class="q-panel-box">
              <div class="q-score">
                <p><strong>24 orders against 23 payments</strong>Data Studio pairs rows by order number so you can verify missing or changed entries. <em>(Expanded into Spreadsheet Studio in upcoming 1.3.0.)</em></p>
                <ul>
                  <li class="same"><b>19</b>match</li>
                  <li class="changed"><b>3</b>changed</li>
                  <li class="missing"><b>2</b>not paid</li>
                  <li class="extra"><b>1</b>no order</li>
                </ul>
              </div>
              <table class="q-diff">
                <thead><tr><th scope="col">Order</th><th scope="col">orders.csv</th><th scope="col">payments.csv</th><th scope="col">Result</th></tr></thead>
                <tbody>
                  <tr v-for="[kind, id, name, left, right, result] in rows" :key="id" :class="kind">
                    <th scope="row">{{ id }}<small>{{ name }}</small></th>
                    <td>{{ left || '—' }}</td><td>{{ right || '—' }}</td><td><span>{{ result }}</span></td>
                  </tr>
                </tbody>
              </table>
            </div>
          </div>

          <div id="scene-video" class="q-scene q-scene-video" :class="{ on: current === 'video' }" :inert="current !== 'video' ? '' : undefined" role="tabpanel" aria-labelledby="tab-video">
            <a class="q-window" :href="video" target="_blank" rel="noopener" aria-label="Enlarge the video tool screenshot">
              <img :src="video" alt="Video converter with a preview, a timeline with two ranges removed and format settings" width="2466" height="1840" loading="lazy" decoding="async">
            </a>
            <ul>
              <li v-for="[title, detail] in videoTools" :key="title"><strong>{{ title }}</strong>{{ detail }}</li>
            </ul>
          </div>

          <div id="scene-email" class="q-scene q-scene-email" :class="{ on: current === 'email' }" :inert="current !== 'email' ? '' : undefined" role="tabpanel" aria-labelledby="tab-email">
            <ol class="q-flow">
              <li><Icon name="code" :size="20" /><strong>Your app sends mail</strong><span>A sign-up, invoice or reset</span></li>
              <li class="q-catch"><Icon name="shield" :size="20" /><strong>QuireHut catches it</strong><span>Locally on the port you choose</span></li>
              <li><Icon name="mail" :size="20" /><strong>You inspect it here</strong><span>Check widths, links and codes</span></li>
            </ol>
            <a class="q-window" :href="mail" target="_blank" rel="noopener" aria-label="Enlarge the Email Sandbox screenshot">
              <img :src="mail" alt="The same captured sample email at desktop and mobile widths in Email Sandbox" width="2560" height="1600" loading="lazy" decoding="async">
            </a>
            <p class="q-safe"><Icon name="lock" :size="16" />Nothing is ever delivered to a real person, whatever address your app uses.</p>
          </div>
        </div>
        <p class="q-guide-link">
          <a v-for="[id, name, , anchor] in tools" v-show="current === id" :key="id" :href="withBase(anchor)">Read the {{ name }} guide<Icon name="arrow" :size="16" /></a>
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
          <p class="q-sub">Focused guides for {{ release.tag }}. Plain steps, real limits.</p>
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
          <p>Work on PDFs, photos, spreadsheets and media locally without creating an account or uploading your documents.</p>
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
            <p class="q-sub">Eight local Developer Tools in {{ release.tag }} plus command-line automation and open-source Rust engines.</p>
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
