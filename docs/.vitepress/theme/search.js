// What the search window shows, without markup.
import { searchCatalog } from './featureSearch.js'
import { developerTools, href, sections } from './nav.js'

const more = {
  start: ['download', 'Download and install'],
  'download-safety': ['shield', 'Download safety'],
  tools: ['layers', 'Features'],
  'whats-new': ['layers', 'What’s new'],
  pdfs: ['pdf', 'PDFs and forms guide'],
  spreadsheets: ['table', 'Spreadsheet Studio guide'],
  documents: ['text', 'Document Studio guide'],
  notes: ['book', 'Notes & Reminders guide'],
  'images-scans': ['image', 'Pictures, scans and OCR guide'],
  markdown: ['text', 'Markdown Studio guide'],
  'media-capture': ['media', 'Video, audio and capture guide'],
  'computer-care': ['gauge', 'Computer Care guide'],
  'files-automation': ['layers', 'Files and automation guide'],
  recognition: ['scan', 'Text recognition tests'],
  models: ['layers', 'Optional models'],
  'limitations-reference': ['help', 'Gaps and platforms'],
  benchmarks: ['gauge', 'Benchmarks']
}
const pages = Object.fromEntries(sections.flatMap(section => section.items).filter(([, , , link]) => !link.includes('#')).map(([icon, name, , link]) => [link.slice(1), [icon, name]]))
Object.assign(pages, more, { developers: ['code', 'Developers'] })

// The index holds text taken from the finished page, where these are still written as code.
const written = { amp: '&', lt: '<', gt: '>', quot: '"', nbsp: ' ' }
export const plain = text => (text ?? '')
  .replace(/<[^>]*>/g, '')
  .replace(/&(?:#(\d+)|#x([\da-f]+)|(\w+));/gi, (all, ten, hex, name) => ten || hex ? String.fromCodePoint(ten ? +ten : parseInt(hex, 16)) : written[name] ?? all)
  .replace(/[\u200b\s]+/g, ' ').trim()

// Named tools and common everyday queries open their canonical guide before secondary mentions.
const preferredTargets = new Map(
  developerTools.map(([, title, , hash]) => [title.toLowerCase(), '/developer-tools.html' + hash])
)
preferredTargets.set('developer tools', '/developer-tools.html#developer-tools-and-email-sandbox')
preferredTargets.set('code from json', '/developer-tools.html#json-studio')
preferredTargets.set('structured data', '/developer-tools.html#json-studio')
preferredTargets.set('qr code', '/developer-tools.html#qr-barcodes')
preferredTargets.set('barcode', '/developer-tools.html#qr-barcodes')
for (const [section, terms] of Object.entries({
  'text-encoding': ['base64', 'unicode', 'url', 'html entities', 'pipeline', 'windows-1252', 'utf-16', 'iso-8859-1'],
  'dev-utilities': ['regex', 'uuid', 'unix time', 'timestamp', 'cron'],
  'logs-env-compare': ['log filter', '.env', 'compare settings', 'large logs'],
  'har-jwt-inspector': ['har', 'har inspector', 'jwt', 'jwt decoder'],
  'design-web-helpers': ['html preview', 'css units', 'gradient', 'wcag contrast'],
  'qr-barcodes': ['ean-13', 'code 128', 'check image', 'printable pdf labels']
})) {
  for (const term of terms) preferredTargets.set(term, '/developer-tools.html#' + section)
}

for (const [target, terms] of Object.entries({
  '/guides/spreadsheets.html#compare-spreadsheets-offline': ['data studio', 'spreadsheet studio', 'compare spreadsheets', 'compare spreadsheet', 'reconcile spreadsheets'],
  '/guides/documents.html#edit-word-document': ['document studio', 'word studio', 'edit word', 'edit docx'],
  '/guides/notes.html#local-notes': ['notes and reminders', 'notes & reminders', 'new note', 'reminders'],
  '/guides/pdfs.html#compress-a-pdf-to-500-kb': ['500 kb', '500kb', 'compress pdf', 'compress a pdf'],
  '/guides/pdfs.html#redact-a-pdf': ['redact', 'redact pdf', 'redact a pdf', 'redaction'],
  '/guides/pdfs.html#convert-pdfs-and-office': ['pdf to word', 'word to pdf', 'documents to pdf', 'excel to pdf', 'spreadsheet to pdf', 'slides to pdf', 'pdf for archiving'],
  '/guides/pdfs.html#check-and-protect': ['protect pdf', 'remove password', 'password', 'compare documents'],
  '/guides/pdfs.html#print-documents': ['print', 'print pdf'],
  '/guides/images-scans.html#make-a-scan-searchable': ['make a scan searchable', 'ocr'],
  '/guides/images-scans.html#scan-from-a-device': ['scanner', 'scan from scanner'],
  '/guides/media-capture.html#platform-recording-differences': ['record sound', 'screen recording', 'computer sound', 'system audio'],
  '/guides/computer-care.html#space-map-and-duplicates': ['computer care', 'system care', 'hidden space'],
  '/start.html#install-on-macos': ['mac intel', 'apple silicon']
})) {
  for (const term of terms) preferredTargets.set(term, target)
}

export function normalizeSearchQuery(query) {
  return String(query ?? '')
    .trim()
    .replace(/(\d)(kb|mb|gb|px|dpi)\b/gi, '$1 $2')
    .replace(/\s+/g, ' ')
}

// Where a person who types this most likely wants to go: a named place first, then the best tool in the
// list of features. A tool must match well, because a guide can also answer a question in plain words.
export function bestTarget(query) {
  const raw = String(query ?? '').trim().toLowerCase()
  const named = preferredTargets.get(raw) ?? preferredTargets.get(normalizeSearchQuery(query).toLowerCase())
  if (named) return named
  const { supported, unsupportedNotices } = searchCatalog({ query })
  if (unsupportedNotices.length) return href(unsupportedNotices[0].link)
  return supported[0]?._score >= 36 ? href(supported[0].link) : undefined
}

/** `read` gives a section of the index that the search itself did not find. */
export function preferTool(hits, query, read = () => undefined) {
  const id = bestTarget(query)
  if (!id) return hits
  const target = hits.find(hit => hit.id === id) ?? read(id)
  return target ? [target, ...hits.filter(hit => hit !== target)] : hits
}

/** Read one section of the index by its address. */
export const sectionOf = index => id => {
  const stored = index.has(id) && index.getStoredFields(id)
  return stored ? { id, terms: [], ...stored } : undefined
}

/** What to say first about something QuireHut cannot do. */
export const notYet = query => searchCatalog({ query }).unsupportedNotices[0]

/** The best results, collected under the page they are on. The page with the best result is first. */
export function groups(hits, technical, most = 16, each = 5) {
  const byPage = new Map()
  let left = most
  for (const hit of hits) {
    const page = hit.id.replace(/[#?].*$/, '').replace(/^.*\//, '').replace(/\.html$/, '')
    const [icon, name] = pages[page] ?? ['book', plain(hit.titles[0] ?? hit.title)]
    const group = byPage.get(page) ?? { page, icon, name, technical: technical.includes(page), rows: [] }
    // The top of a long page is no help when the right part of it is listed.
    if (group.rows.length === each || (group.rows.length && !hit.titles.length && !found(hit.title, hit.terms))) continue
    group.rows.push({ id: hit.id, title: plain(hit.title), text: plain(hit.text), terms: hit.terms })
    byPage.set(page, group)
    if (!--left) break
  }
  return [...byPage.values()]
}

const start = terms => new RegExp(`(?<![\\p{L}\\p{N}])(?:${[...terms].sort((a, b) => b.length - a.length).map(term => term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})`, 'giu')

const found = (text, terms) => terms.length > 0 && start(terms).test(text)

/** A few words around the first place that was found. */
export function excerpt(text, terms, before = 40, length = 200) {
  const at = terms.length ? text.search(start(terms)) : 0
  if (at <= before) return text.slice(0, length)
  const from = text.indexOf(' ', at - before) + 1
  return '… ' + text.slice(Math.min(from, at), from + length)
}

/** The text in parts, so that what was found can be marked without writing HTML. */
export function pieces(text, terms) {
  if (!terms.length) return [{ text }]
  const parts = []
  let done = 0
  for (const { 0: word, index } of text.matchAll(start(terms))) {
    if (index > done) parts.push({ text: text.slice(done, index) })
    parts.push({ text: word, hit: true })
    done = index + word.length
  }
  if (done < text.length) parts.push({ text: text.slice(done) })
  return parts
}
