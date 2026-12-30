import { readFileSync } from 'node:fs'

export const site = 'https://quirehut.golamsorwar.com/'
export const repo = 'https://github.com/golam-sorwar/QuireHut'
export const guides = ['help', 'whats-new', 'developers', 'developer-tools', 'privacy', 'start']
const releaseAssets = JSON.parse(readFileSync(new URL('./release-assets.json', import.meta.url), 'utf8'))

const descriptions = {
  index: 'One private desktop suite for PDFs, spreadsheets, Word documents, notes, images, video, Computer Care and developer tools. Free and open source for Windows, macOS and Linux.',
  start: 'Download the latest QuireHut installer for Windows, Apple silicon or Intel Macs, Ubuntu, Debian or AppImage. Verify the checksum, install and update.',
  'download-safety': 'Understand Windows SmartScreen and macOS Gatekeeper warnings, check the official source and SHA256 checksum, and know when to stop.',
  tools: 'Search and filter every QuireHut capability by task, operating system or release availability, and open focused guides for PDFs, spreadsheets, documents, notes, media and developer tools.',
  'whats-new': 'Compare the current published QuireHut installer with the latest implemented studios, including Spreadsheet Studio, Document Studio, Notes and Reminders and API Studio.',
  'guides/pdfs': 'Compress a PDF to 500 KB, edit paragraphs in place, permanently redact sensitive text, fill and sign forms, convert Office files and extract PDF tables to Excel offline.',
  'guides/spreadsheets': 'Edit multi-sheet Excel workbooks, write formulas, build charts and compare two spreadsheets offline in Spreadsheet Studio (formerly Data Studio).',
  'guides/documents': 'Edit Word (.docx) copies in page view with a margin ruler, live contents lists, tracked suggestions, mail-merge letters and PDF preview in Document Studio.',
  'guides/notes': 'Keep private local Markdown notes with checklists, repeating reminders, document links and Evernote, Keep or Notion imports in Notes and Reminders.',
  'guides/images-scans': 'Make scans searchable with 60 bundled OCR languages, straighten phone photos, resize images and ID photos, remove backgrounds and scan on macOS or Linux.',
  'guides/markdown': 'Write Markdown beside a live preview with tables, formulas and Mermaid diagrams, then export cleanly to tagged PDF, Word or HTML offline.',
  'guides/media-capture': 'Take screenshots, record your screen with microphone audio, cut and convert video or extract audio locally, with Windows, macOS and Linux differences.',
  'guides/computer-care': 'Explore disk space and hidden storage, find exact duplicate files or similar photos, tidy Downloads and undo moves safely with QuireHut Computer Care.',
  'guides/files-automation': 'Preview bulk file renames, compare and sync folders, pack ZIP or TAR archives, copy memory cards safely and run batch recipes offline.',
  help: 'Complete reference manual for PDFs, Spreadsheet Studio, Document Studio, Notes and Reminders, Computer Care, Markdown, pictures, video, batch jobs and Browser.',
  shortcuts: 'Use keyboard shortcuts to open files, find tools, edit documents and check for updates on Windows, Linux and macOS.',
  troubleshooting: 'Resolve installer warnings, old app versions, Linux package problems, missing recording audio and unsupported files in QuireHut.',
  cli: 'Run QuireHut from the command line to compress PDFs, resize images, export Markdown, recognise text and automate local file processing.',
  formats: 'Check which document, image, video and audio formats QuireHut reads and writes, and what can change during conversion.',
  diagrams: 'Write diagrams, charts and maps in Markdown, check supported syntax and preview what QuireHut can draw in a PDF.',
  recognition: 'Review local text recognition language coverage, test methods and accuracy limits before creating searchable PDFs.',
  models: 'Prepare and install optional local translation and image models for QuireHut, including offline setup and storage requirements.',
  limits: 'See how large your files, PDFs, pictures and spreadsheets can be in QuireHut, and what to do when you need more.',
  'limits-reference': 'Find each QuireHut limit with its kind, its source file and the constant that sets it.',
  'developer-tools': 'Use API Studio to test a local server. Explore JSON, encode text, compare logs and settings, preview HTML, capture test mail and make barcodes.',
  limitations: 'Check what QuireHut can’t do yet with PDFs, pictures, scans, video and spreadsheets, and what to do instead.',
  'limitations-reference': 'Read the technical gaps in QuireHut by area and platform, including video encoders and what was not verified.',
  privacy: 'Learn what QuireHut saves on your computer, how to control history and recovery, and when optional update checks contact GitHub.',
  security: 'Understand file handling, worker isolation, signed updates and platform differences. Find the private security reporting channel.',
  developers: 'Start a local SMTP test with Email Sandbox, explore the open-source code, build QuireHut and contribute fixes or guides.',
  architecture: 'Follow a file through the Vue interface, broker, local workers and export layer, and see the engines behind QuireHut.',
  performance: 'Read measured startup times, memory use and processing results for QuireHut with the hardware and test conditions.',
  benchmarks: 'Inspect local engine checks for PDF compression, editing and conversion with synthetic documents and independent readers.'
}

const titles = {
  start: 'Download and install for Windows, Mac and Linux',
  'download-safety': 'Download safety and installer warnings',
  tools: 'Features and capability finder',
  'whats-new': 'What’s new in QuireHut',
  'guides/pdfs': 'PDFs, forms, redaction and tables',
  'guides/spreadsheets': 'Spreadsheet Studio',
  'guides/documents': 'Document Studio (Word & letters)',
  'guides/notes': 'Notes & Reminders',
  'guides/images-scans': 'Pictures, scans and OCR',
  'guides/markdown': 'Markdown Studio and PDF publishing',
  'guides/media-capture': 'Video, audio and screen capture',
  'guides/computer-care': 'QuireHut Computer Care guide',
  'guides/files-automation': 'Files, safe copy and batch jobs',
  help: 'User manual',
  developers: 'Developer tools and contributions',
  limits: 'File limits',
  limitations: 'What QuireHut can’t do yet',
  formats: 'Supported file formats',
  cli: 'Command line reference'
}

// Page data keeps the head in sync on both direct visits and client-side navigation.
export function metadata(page) {
  const name = page.relativePath.replace(/\.md$/, '')
  const home = name === 'index'
  const url = new URL(home ? '' : name + '.html', site).href
  const title = titles[name] || page.title
  const description = descriptions[name] || page.description
  const preview = new URL('preview.jpg', site).href
  const head = [
    ...(page.frontmatter.head || []),
    ['link', { rel: 'canonical', href: url }],
    ['meta', { property: 'og:site_name', content: 'QuireHut' }],
    ['meta', { property: 'og:type', content: home ? 'website' : 'article' }],
    ['meta', { property: 'og:url', content: url }],
    ['meta', { property: 'og:title', content: home ? title : title + ' | QuireHut' }],
    ['meta', { property: 'og:description', content: description }],
    ['meta', { property: 'og:image', content: preview }],
    ['meta', { property: 'og:image:alt', content: 'QuireHut desktop file tools with the PDF editor open' }],
    ['meta', { name: 'twitter:card', content: 'summary_large_image' }]
  ]
  if (home) {
    head.push(['script', { type: 'application/ld+json' }, JSON.stringify({
      '@context': 'https://schema.org',
      '@type': 'SoftwareApplication',
      name: 'QuireHut',
      url,
      description,
      image: preview,
      applicationCategory: 'UtilitiesApplication',
      operatingSystem: 'Windows, macOS, Linux',
      softwareVersion: releaseAssets.version,
      isAccessibleForFree: true,
      license: repo + '/blob/main/LICENSE',
      downloadUrl: new URL('start.html', site).href,
      offers: { '@type': 'Offer', price: 0, priceCurrency: 'USD' }
    })])
  }
  const pageClass = guides.includes(name) ? 'q-guide' : page.frontmatter.pageClass
  return { title, description, frontmatter: { ...page.frontmatter, head, pageClass } }
}
