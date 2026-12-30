<script setup>
import { withBase } from 'vitepress'
import Icon from './Icon.vue'
import { href } from './nav.js'
import { CURRENT_RELEASE } from './catalog.js'
import pdfShot from '../../screenshots/show-pdf.webp'
import dataShot from '../../screenshots/data-studio.webp'
import scanShot from '../../screenshots/scan.webp'
import markdownShot from '../../screenshots/markdown.webp'
import captureShot from '../../screenshots/capture.webp'
import careShot from '../../screenshots/computer-care.png'
import filesShot from '../../screenshots/files.webp'
import devShot from '../../screenshots/json-studio.png'

const modules = [
  {
    id: 'mod-pdf',
    title: 'PDF editor, forms & conversion',
    icon: 'pdf',
    intro: 'Rewrite paragraphs where they stand, shrink files to exact upload limits, fill and sign forms, merge pages and pull tables into Excel.',
    example: 'A student compresses a 4 MB scanned application under 500 KB and checks small print at 200% zoom before submitting.',
    points: [
      'Edit paragraphs in place while preserving unchanged lines and fonts',
      'Custom size limits (such as 500 KB) verified on the finished file',
      'Fillable forms, visual marks, .p12/.pfx signatures and permanent image redaction'
    ],
    platforms: 'Windows, macOS & Linux · 100% offline',
    limit: 'Older XFA forms cannot be filled; digital signing uses certificate files rather than system keychains.',
    shot: pdfShot,
    alt: 'QuireHut PDF editor showing page thumbnails, inline paragraph editing and font settings',
    width: 2880,
    height: 1800,
    guide: '/tools#pdfs-and-forms',
    manual: '/help#edit-a-pdf'
  },
  {
    id: 'mod-data',
    title: 'Data Studio (spreadsheets & reconciliation)',
    icon: 'table',
    intro: 'Compare two spreadsheets by a key such as order number, filter and clean messy exports, join tables and save review reports without uploading financial data.',
    example: 'An office or finance employee compares orders.csv against payments.csv to spot missing payments and changed amounts.',
    points: [
      'Opens CSV, TSV, Excel (.xlsx), JSON, XML, HTML, Markdown and pasted cells',
      'Highlights matched, changed, missing and unmatched rows clearly',
      'Exports review workbooks to Excel or exceptions to CSV'
    ],
    platforms: 'Windows, macOS & Linux · 100% offline',
    limit: 'Named Data Studio in v1.1.0; full cell, formula and chart editing arrives as Spreadsheet Studio in upcoming 1.3.0.',
    shot: dataShot,
    alt: 'Data Studio comparing two spreadsheets and highlighting changed and missing rows',
    width: 2466,
    height: 1290,
    guide: '/tools#data-studio',
    manual: '/help#data-studio'
  },
  {
    id: 'mod-images',
    title: 'Pictures, scans & text recognition (OCR)',
    icon: 'scan',
    intro: 'Resize photos to exact dimensions or ID upload rules, remove backgrounds locally, straighten phone photos and make scans searchable across 60 bundled languages.',
    example: 'A teacher photographs printed handouts, straightens the page edges and creates one searchable PDF.',
    points: [
      'Exact pixel resizing, 600 × 600 px ID presets and target file sizes',
      'Built-in offline background removal with touch-up brush',
      'Direct scanner support on macOS and Linux (SANE); 60 bundled OCR languages'
    ],
    platforms: 'Windows, macOS & Linux · Direct scanner on macOS & Linux only',
    limit: 'OCR reads printed text, not handwriting. Camera RAW is unsupported; HEIC depends on system support on macOS and Windows.',
    shot: scanShot,
    alt: 'Corner handles straightening a photographed document page before making it searchable',
    width: 2560,
    height: 1600,
    guide: '/tools#pictures-and-scans',
    manual: '/help#recognise-text-in-scans'
  },
  {
    id: 'mod-markdown',
    title: 'Markdown Studio & PDF publishing',
    icon: 'text',
    intro: 'Write structured notes and reports beside a live preview with tables, formulas and diagrams, then export cleanly to tagged PDF, Word or static HTML.',
    example: 'Draft a project plan with a flowchart and table, preview exact printed pages, and save a PDF with a table of contents.',
    points: [
      'Side-by-side source, reading view and finished PDF page preview',
      'Built-in tables, math formulas and Mermaid diagrams',
      'Leaves untouched source bytes unchanged and never fetches remote images'
    ],
    platforms: 'Windows, macOS & Linux · 100% offline',
    limit: 'Only local pictures and data files you explicitly allow are included in exports.',
    shot: markdownShot,
    alt: 'Markdown Studio showing source text beside a rendered preview with a table and flowchart',
    width: 2560,
    height: 1600,
    guide: '/tools#markdown-studio',
    manual: '/help#markdown-studio'
  },
  {
    id: 'mod-media',
    title: 'Video, audio & screen capture',
    icon: 'media',
    intro: 'Take screenshots or guided scrolling captures, record walkthroughs, cut unwanted sections from clips, convert formats and extract soundtracks locally.',
    example: 'A creator trims two pauses out of a demo video, extracts an MP3 audio track and checks a 5-second preview before saving.',
    points: [
      'Convert, compress, trim, split, join, subtitle and extract audio without installing extras',
      'Area, window, display and guided scrolling screenshots with colour & pixel tools',
      'Crash-safe segmented screen recordings with microphone capture'
    ],
    platforms: 'Windows, macOS & Linux · Platform audio/plugin notes apply',
    limit: 'Computer sound and region-only recording are Windows-only (untested on hardware). Linux needs GStreamer bad + libav plug-ins and Repair before editing. HEVC videos copy only.',
    shot: captureShot,
    alt: 'Capture and record workspace inspecting a screenshot with annotation and measurement controls',
    width: 2560,
    height: 1600,
    guide: '/tools#capture-and-media',
    manual: '/help#capture-and-record'
  },
  {
    id: 'mod-care',
    title: 'QuireHut Computer Care',
    icon: 'gauge',
    intro: 'Understand where disk space went, uncover hidden storage, find exact duplicate files or similar photos, tidy Downloads and review apps with reversible Recovery.',
    example: 'Locate gigabytes of old caches and duplicate downloads, move selected items to Recovery and undo the move at any time.',
    points: [
      'Space Map, Hidden space, exact copy finder and Downloads organiser',
      'Review installed apps, startup items and browser caches before changing anything',
      'Safety Net Recovery keeps moved files restorable even after restarting'
    ],
    platforms: 'Windows, macOS & Linux · Folder permissions vary by OS',
    limit: 'Moving files to Recovery stays on the same drive and frees no space until you confirm permanent deletion on eligible caches.',
    shot: careShot,
    alt: 'QuireHut Computer Care grouping Downloads files by type and showing disk space usage',
    width: 2560,
    height: 1600,
    guide: '/tools#quirehut-computer-care',
    manual: '/help#quirehut-computer-care'
  },
  {
    id: 'mod-files',
    title: 'Files, batch jobs & safe copying',
    icon: 'layers',
    intro: 'Preview bulk renames, compare and sync folders, pack ZIP or TAR archives, copy memory cards with read-back verification and automate repeated steps.',
    example: 'A finance officer tests a batch rule on one sample invoice before renaming and converting 120 files in one queue.',
    points: [
      'Preview every filename change before applying, with one-click Undo last rename',
      'Safe file copy reads every copied file back to verify contents',
      'Save repeatable recipes and run them across folders'
    ],
    platforms: 'Windows, macOS & Linux · 100% offline',
    limit: '7z archives are not supported. Folder rules run only while QuireHut is open.',
    shot: filesShot,
    alt: 'Files workspace previewing original filenames beside proposed bulk-renamed outputs',
    width: 2560,
    height: 1600,
    guide: '/tools#files-and-automation',
    manual: '/help#files'
  },
  {
    id: 'mod-dev',
    title: 'Developer Tools & command line',
    icon: 'code',
    intro: 'Eight local utilities built into v1.1.0: JSON Studio, Text & Encoding, Logs & .env Compare with secret masking, HAR & JWT Inspector, Email Sandbox, QR & Barcode labels, Design Helpers and Dev Utilities.',
    example: 'A developer catches local sign-in emails in Email Sandbox without sending real mail, or formats and diffs JSON payloads offline.',
    points: [
      'Secret masking stays active when copying or saving log and .env reports',
      'Local test mail capture never delivers messages or opens external links',
      'Command-line tool automates PDF, image, OCR, Markdown and mail workflows'
    ],
    platforms: 'Windows, macOS & Linux · Local only in v1.1.0',
    limit: 'API Studio (9th tool) and local request runs from the command line arrive in upcoming version 1.3.0.',
    shot: devShot,
    alt: 'Developer Tools showing JSON Studio formatting and inspecting sample order data',
    width: 2560,
    height: 1600,
    guide: '/developer-tools',
    manual: '/cli'
  }
]
</script>

<template>
  <section class="qh-modules" aria-labelledby="major-modules-heading">
    <div class="qh-modules-head">
      <h2 id="major-modules-heading">Every major module in {{ CURRENT_RELEASE }}</h2>
      <p>Authentic screens from QuireHut. Select any screenshot to inspect it at full size.</p>
    </div>

    <div class="qh-module-list">
      <article v-for="(mod, idx) in modules" :id="mod.id" :key="mod.id" class="qh-module" :class="{ reverse: idx % 2 === 1 }">
        <div class="qh-module-copy">
          <div class="qh-module-kicker">
            <span class="q-chip"><Icon :name="mod.icon" :size="18" /></span>
            <span class="qh-pill qh-pill-subtle">Included in {{ CURRENT_RELEASE }}</span>
          </div>
          <h3>{{ mod.title }}</h3>
          <p class="qh-module-intro">{{ mod.intro }}</p>
          <p class="qh-module-example"><strong>Real-world example:</strong> {{ mod.example }}</p>
          <ul class="qh-module-points">
            <li v-for="point in mod.points" :key="point">{{ point }}</li>
          </ul>
          <dl class="qh-module-meta">
            <div>
              <dt>Availability</dt>
              <dd>{{ mod.platforms }}</dd>
            </div>
            <div>
              <dt>Important note</dt>
              <dd>{{ mod.limit }}</dd>
            </div>
          </dl>
          <div class="qh-module-links">
            <a class="qh-btn qh-btn-primary" :href="withBase(href(mod.guide))">Step-by-step guide</a>
            <a class="qh-btn qh-btn-secondary" :href="withBase(href(mod.manual))">Detailed manual</a>
          </div>
        </div>

        <figure class="qh-module-media">
          <button
            type="button"
            class="qh-shot-btn"
            :data-lightbox-src="mod.shot"
            :data-lightbox-alt="mod.alt"
            :aria-label="'Enlarge screenshot: ' + mod.alt"
          >
            <img :src="mod.shot" :alt="mod.alt" :width="mod.width" :height="mod.height" loading="lazy" decoding="async">
            <span class="qh-shot-hint">Click to enlarge</span>
          </button>
          <figcaption>{{ mod.alt }}</figcaption>
        </figure>
      </article>
    </div>
  </section>
</template>

<style scoped>
.qh-modules {
  margin: 36px 0 40px;
}
.qh-modules-head h2 {
  margin: 0 0 6px !important;
  padding: 0 !important;
  border: 0 !important;
}
.qh-modules-head p {
  margin: 0 0 22px !important;
  font-size: 15px;
  color: var(--qh-ink-muted);
}
.qh-module-list {
  display: grid;
  gap: 28px;
}
.qh-module {
  display: grid;
  grid-template-columns: minmax(0, 1.05fr) minmax(0, 1fr);
  gap: 24px;
  align-items: center;
  padding: 24px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-xl);
  background: var(--qh-bg);
}
.qh-module.reverse .qh-module-media {
  order: -1;
}
.qh-module-kicker {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
}
.qh-module-copy h3 {
  margin: 0 0 8px !important;
  font-size: 21px !important;
  font-weight: 700;
  line-height: 1.25;
  letter-spacing: -0.02em;
  color: var(--qh-ink);
}
.qh-module-intro {
  margin: 0 0 10px !important;
  font-size: 14.5px;
  line-height: 1.6;
  color: var(--qh-ink);
}
.qh-module-example {
  margin: 0 0 12px !important;
  padding: 10px 12px;
  border-left: 3px solid var(--qh-accent);
  border-radius: 0 var(--qh-radius-sm) var(--qh-radius-sm) 0;
  background: var(--qh-surface);
  font-size: 13.5px;
  line-height: 1.5;
  color: var(--qh-ink-muted);
}
.qh-module-example strong {
  color: var(--qh-ink);
}
.qh-module-points {
  margin: 0 0 14px !important;
  padding-left: 18px !important;
  font-size: 13.5px;
  line-height: 1.55;
  color: var(--qh-ink-muted);
}
.qh-module-points li {
  margin: 4px 0 !important;
}
.qh-module-meta {
  display: grid;
  gap: 6px;
  margin: 0 0 16px;
  padding: 10px 12px;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-md);
  background: var(--qh-surface);
  font-size: 12.5px;
}
.qh-module-meta dt {
  font-weight: 700;
  color: var(--qh-ink);
}
.qh-module-meta dd {
  margin: 1px 0 0;
  line-height: 1.45;
  color: var(--qh-ink-muted);
}
.qh-module-links {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.qh-module-links .qh-btn {
  min-height: 40px;
  padding: 0 16px;
  font-size: 13.5px;
}
.qh-module-media {
  margin: 0;
}
.qh-shot-btn {
  position: relative;
  display: block;
  width: 100%;
  padding: 0;
  border: 1px solid var(--qh-border);
  border-radius: var(--qh-radius-md);
  overflow: hidden;
  background: var(--qh-surface);
  box-shadow: var(--qh-shadow-md);
  cursor: zoom-in;
  text-align: left;
}
.qh-shot-btn img {
  display: block;
  width: 100%;
  height: auto;
  border: 0 !important;
  border-radius: 0 !important;
  box-shadow: none !important;
}
.qh-shot-hint {
  position: absolute;
  right: 10px;
  bottom: 10px;
  padding: 4px 10px;
  border-radius: var(--qh-radius-pill);
  background: #0b1220cc;
  color: #fff;
  font-size: 11.5px;
  font-weight: 600;
}
.qh-module-media figcaption {
  margin-top: 8px;
  font-size: 12.5px;
  line-height: 1.45;
  color: var(--qh-ink-muted);
}

@media (max-width: 959px) {
  .qh-module {
    grid-template-columns: minmax(0, 1fr);
    padding: 18px;
    gap: 18px;
  }
  .qh-module.reverse .qh-module-media {
    order: 0;
  }
}
@media (max-width: 640px) {
  .qh-module {
    padding: 14px;
  }
  .qh-module-links .qh-btn {
    width: 100%;
  }
}
</style>
