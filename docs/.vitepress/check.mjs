// Check the rendered URLs, including anchors. The site is at the top of its own domain.
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import MiniSearch from 'minisearch'
import config from './config.mjs'
import { everyday, technical } from './audience.mjs'
import { CURRENT_VERSION, capabilities, isInRelease, longDate, platformSupport, unsupportedTopics } from './theme/catalog.js'
import { normalizeText, searchCatalog } from './theme/featureSearch.js'
import { groups, normalizeSearchQuery, notYet, plain, preferTool, sectionOf } from './theme/search.js'
import { href, sections } from './theme/nav.js'

const dist = '.vitepress/dist'
const files = new Set(readdirSync(dist, { recursive: true }).map(name => name.replaceAll('\\', '/')))
const pages = new Map([...files].filter(f => f.endsWith('.html')).map(f => [f, readFileSync(join(dist, f), 'utf8')]))
const root = new URL('https://quirehut.golamsorwar.com/')
let checked = 0
for (const [file, html] of pages) {
  if (!/<html\b[^>]* lang="en"/.test(html)) throw new Error('Missing page language in ' + file)
  for (const [img] of html.matchAll(/<img\b[^>]*>/g)) {
    // Vue emits a bare alt attribute for decorative images.
    if (!/\salt(?:=|\s|>)/.test(img)) throw new Error('Missing image alternative in ' + file)
    if (!/\swidth="\d+"/.test(img) || !/\sheight="\d+"/.test(img)) {
      throw new Error('Missing explicit width/height on image in ' + file + ': ' + img)
    }
    if (!/fetchpriority="high"/.test(img) && /screenshots\//.test(img)) {
      if (!/\sloading="lazy"/.test(img) || !/\sdecoding="async"/.test(img)) {
        throw new Error('Missing lazy/async attributes on screenshot in ' + file + ': ' + img)
      }
    }
  }
  for (const [, path] of html.matchAll(/(?:href|src)="([^"]+)"/g)) {
    const url = new URL(path, new URL(file, root))
    if (url.origin !== root.origin) continue
    const name = decodeURIComponent(url.pathname.slice(root.pathname.length)) || 'index.html'
    const id = decodeURIComponent(url.hash.slice(1))
    if (!url.pathname.startsWith(root.pathname) || !files.has(name) ||
        (id && !pages.get(name)?.includes('id="' + id + '"'))) {
      throw new Error('Unresolved link in ' + file + ' to ' + path)
    }
    checked++
  }
}
console.log('Verified', checked, 'internal links and assets on', pages.size, 'pages')

// Keep the guide, its shortcuts and older bookmarks aligned with the desktop picker.
const catalogue = readFileSync('../apps/desktop/src/lib/devtools/catalogue.ts', 'utf8').match(/export const DEV_TOOLS\b.*?\n\];/s)?.[0] ?? ''
const tools = [...catalogue.matchAll(/^\s+title: ['"]([^'"]+)['"]/gm)].map(([, title]) => title)
const guide = pages.get('developer-tools.html')
const cards = guide.match(/<ul [^>]*id="other-tools"[^>]*>(.*?)<\/ul>/s)?.[1] ?? ''
const allCardLinks = [...cards.matchAll(/<a href="([^"]+)"[^>]*>.*?<strong>([^<]+)<\/strong>/gs)]
const seenCardTargets = new Set()
const seenCardTitles = new Set()
for (const [, rawHref, rawLabel] of allCardLinks) {
  const normalized = new URL(rawHref, new URL('developer-tools.html', root)).href
  const title = plain(rawLabel)
  if (seenCardTargets.has(normalized) || seenCardTitles.has(title)) {
    throw new Error('Duplicate Developer Tool card in developer-tools.html: ' + title + ' -> ' + rawHref)
  }
  seenCardTargets.add(normalized)
  seenCardTitles.add(title)
}
const shortcuts = allCardLinks.map(([, rawHref, rawLabel]) => [
  rawHref,
  new URL(rawHref, new URL('developer-tools.html', root)).hash.slice(1),
  rawLabel
])
const headings = [...guide.matchAll(/<h2 id="([^"]+)"[^>]*>(.*?)<\/h2>/gs)]
if (!tools.length || allCardLinks.length !== tools.length || headings.length !== tools.length) {
  throw new Error(`Expected ${tools.length} unique Developer Tool cards and headings, got ${allCardLinks.length} cards and ${headings.length} headings`)
}
// A section with no introductory text may be missing from the built search index.
const chunk = [...files].find(file => /\/@localSearchIndexroot\.[^/]+\.js$/.test(file))
if (!chunk) throw new Error('Missing local search index')
const { options, searchOptions } = config.themeConfig.search.options.miniSearch
const index = MiniSearch.loadJSON((await import('./dist/' + chunk)).default, {
  fields: ['title', 'titles', 'text'], ...options, searchOptions
})
const tasks = {
  'json-studio': ['Structured Data', 'Code from JSON'],
  'text-encoding': ['Base64', 'Pipeline', 'Windows-1252', 'UTF-16', 'ISO-8859-1'],
  'dev-utilities': ['UUID', 'Cron'],
  'logs-env-compare': ['.env', 'Log Filter', 'large logs'],
  'har-jwt-inspector': ['JWT Decoder', 'HAR'],
  'design-web-helpers': ['HTML Preview', 'CSS Units'],
  'qr-barcodes': ['Check image', 'EAN-13', 'Code 128', 'QR code', 'Barcode', 'printable PDF labels']
}
for (const [i, title] of tools.entries()) {
  const [, id, label] = shortcuts[i]
  if (title !== plain(label) || id !== headings[i][1] || title !== plain(headings[i][2])) {
    throw new Error('Check the shortcut and heading for ' + title)
  }
  const target = '/developer-tools.html#' + id
  for (const query of [title, ...(tasks[id] ?? [])]) {
    let hits = index.search(query, { combineWith: 'AND' })
    if (!hits.length) hits = index.search(query)
    if (preferTool(hits, query)[0]?.id !== target) throw new Error('Check search for ' + query)
  }
}
for (const id of ['developer-tools-and-email-sandbox', 'email-sandbox', 'test-emails-locally', 'api-studio']) {
  if (!guide.includes('id="' + id + '"')) throw new Error('Missing Developer Tools bookmark #' + id)
}
// Verify everyday queries, old & new spreadsheet names, focused guides, and preserved anchors.
const everydayQueries = [
  ['Data Studio', '/guides/spreadsheets.html#compare-spreadsheets-offline'],
  ['Spreadsheet Studio', '/guides/spreadsheets.html#compare-spreadsheets-offline'],
  ['500 KB', '/guides/pdfs.html#compress-a-pdf-to-500-kb'],
  ['500kb', '/guides/pdfs.html#compress-a-pdf-to-500-kb'],
  ['redact', '/guides/pdfs.html#redact-a-pdf'],
  ['compare spreadsheets', '/guides/spreadsheets.html#compare-spreadsheets-offline'],
  ['record sound', '/guides/media-capture.html#platform-recording-differences'],
  ['Computer Care', '/guides/computer-care.html#space-map-and-duplicates'],
  ['Mac Intel', '/start.html#install-on-macos']
]
// Search exactly as SearchBox.vue does.
const read = sectionOf(index)
function searchSite(query) {
  const normalized = normalizeSearchQuery(query)
  let hits = index.search(normalized, { combineWith: 'AND' })
  if (!hits.length) hits = index.search(normalized)
  return preferTool(hits, normalized, read)
}
for (const [query, expectedId] of everydayQueries) {
  const top = searchSite(query)[0]?.id
  if (top !== expectedId) {
    throw new Error(`Expected search "${query}" to lead to ${expectedId}, got ${top ?? 'nothing'}`)
  }
}

// What people come for. Both searches must open the same section, and the section must be about it.
// [what someone types, the entry in the list of features, the section, words that must be there]
const journeys = [
  ['PDF Studio', 'pdf-studio', '/guides/pdfs.html#pdf-studio', ['All tools', 'Studios']],
  ['Merge PDFs', 'merge-split-pdf', '/guides/pdfs.html#merge-pdfs', ['order', 'page count']],
  ['Extract pages', 'split-pdf', '/guides/pdfs.html#split-pdf', ['One PDF', 'Separate files']],
  ['Convert PDF', 'pdf-office-convert', '/guides/pdfs.html#convert-pdfs-and-office', ['Create PDF', 'Word']],
  ['Compress PDF to 500KB', 'compress-pdf', '/guides/pdfs.html#compress-a-pdf-to-500-kb', ['500 KB', 'Compress PDF']],
  ['Edit PDF text', 'edit-pdf', '/guides/pdfs.html#edit-a-pdf', ['Edit']],
  ['Protect PDF', 'protect-pdf', '/guides/pdfs.html#check-and-protect', ['Protect PDF', 'password']],
  ['Sign PDF', 'fill-sign-pdf', '/guides/pdfs.html#fill-and-sign-a-pdf', ['signature', 'Sign with a certificate']],
  ['PDF to Excel', 'pdf-to-excel', '/guides/pdfs.html#convert-a-pdf-table-to-excel', ['Excel']],
  ['Word to PDF', 'pdf-office-convert', '/guides/pdfs.html#convert-pdfs-and-office', ['Documents to PDF', 'Word']],
  ['Scan document', 'scan-from-device', '/guides/images-scans.html#scan-from-a-device', ['scanner', 'Windows']],
  ['Remove background', 'remove-background-enlarge', '/guides/images-scans.html#remove-background-and-enlarge', ['Remove background']],
  ['Crop image', 'compress-convert-image', '/guides/images-scans.html#compress-and-clean-photos', ['Crop image']],
  ['Trim video', 'video-audio-tools', '/guides/media-capture.html#convert-video-or-extract-audio', ['remove on the timeline']],
  ['Record screen', 'screen-capture-mic', '/guides/media-capture.html#capture-screenshots-and-record-your-screen', ['Start recording']],
  ['Record computer sound', 'record-computer-audio', '/guides/media-capture.html#platform-recording-differences', ['computer sound', 'Windows', 'macOS', 'Linux']],
  ['Compare spreadsheets', 'spreadsheet-studio', '/guides/spreadsheets.html#compare-spreadsheets-offline', ['Compare two files']],
  ['Spreadsheet Studio', 'spreadsheet-studio', '/guides/spreadsheets.html#compare-spreadsheets-offline', ['Spreadsheet Studio']],
  ['Data Studio', 'spreadsheet-studio', '/guides/spreadsheets.html#compare-spreadsheets-offline', ['Spreadsheet Studio']],
  ['API Studio', 'api-studio', '/developer-tools.html#api-studio', ['Send']],
  ['request editor', 'api-studio', '/developer-tools.html#api-studio', ['Send']],
  ['JSON Studio', 'json-studio', '/developer-tools.html#json-studio', ['JSON']],
  ['Browser', 'browser-writing', '/help.html#browser-and-writing-assistant', ['Browser']],
  ['Writing Assistant', 'browser-writing', '/help.html#browser-and-writing-assistant', ['writing']]
]
for (const [query, id, target, words] of journeys) {
  const feature = searchCatalog({ query }).supported[0]
  if (feature?.id !== id) throw new Error(`The list of features answers "${query}" with ${feature?.id ?? 'nothing'} instead of ${id}`)
  if (href(feature.link) !== target) throw new Error(`The feature for "${query}" opens ${href(feature.link)} instead of ${target}`)
  const top = searchSite(query)[0]
  if (top?.id !== target) throw new Error(`Search "${query}" leads to ${top?.id ?? 'nothing'} instead of ${target}`)
  if (groups([top], technical)[0]?.rows[0]?.id !== target) throw new Error(`Search does not show the section for "${query}"`)
  const text = plain(top.titles.join(' ') + ' ' + top.title + ' ' + top.text).toLowerCase()
  for (const word of words) {
    if (!text.includes(word.toLowerCase())) throw new Error(`The section for "${query}" does not mention "${word}"`)
  }
}
// What it cannot do is said first, in both searches, and never offered as a feature.
for (const [query, id, target] of [
  ['7z', '7z-archives', '/limitations.html#not-available'],
  ['HEVC', 'hevc-convert', '/limitations.html#video-sound-and-recording']
]) {
  if (searchCatalog({ query }).unsupportedNotices[0]?.id !== id || notYet(query)?.id !== id) throw new Error(`No notice that ${query} is not supported`)
  if (searchSite(query)[0]?.id !== target) throw new Error(`Search "${query}" should lead to ${target}`)
}
console.log('Verified', journeys.length + 2, 'search journeys in both searches')

// Automatically verify every historical anchor recorded from origin/main plus newly introduced key anchors.
const historicalAnchors = JSON.parse(readFileSync('.vitepress/historical-anchors.json', 'utf8'))
let historicalChecked = 0
for (const [file, ids] of Object.entries(historicalAnchors)) {
  const html = pages.get(file)
  if (!html) throw new Error(`Missing historical page ${file}`)
  for (const id of ids) {
    if (!html.includes('id="' + id + '"')) {
      throw new Error(`Missing historical anchor #${id} on ${file}`)
    }
    historicalChecked++
  }
}
const extraAnchors = {
  'tools.html': ['tool-guides', 'pdfs-and-forms', 'compress-a-pdf-to-500-kb', 'pictures-and-scans', 'data-studio', 'compare-spreadsheets-offline', 'markdown-studio', 'capture-and-media', 'quirehut-computer-care', 'files-and-automation', 'focused-module-guides'],
  'formats.html': ['video-and-audio'],
  'whats-new.html': ['new-in-1-3-0', 'new-in-1-1-0', 'how-to-stay-up-to-date'],
  'guides/pdfs.html': ['compress-a-pdf-to-500-kb', 'edit-a-pdf', 'redact-a-pdf', 'fill-and-sign-a-pdf', 'merge-pdfs', 'convert-pdfs-and-office', 'convert-a-pdf-table-to-excel', 'check-and-protect', 'print-documents'],
  'guides/spreadsheets.html': ['edit-workbooks', 'compare-spreadsheets-offline'],
  'guides/documents.html': ['edit-word-document', 'letters-and-compare'],
  'guides/notes.html': ['local-notes', 'tasks-and-imports'],
  'guides/images-scans.html': ['make-a-scan-searchable', 'scan-from-a-device', 'resize-an-image', 'compress-and-clean-photos'],
  'guides/media-capture.html': ['capture-screenshots-and-record-your-screen', 'platform-recording-differences', 'convert-video-or-extract-audio'],
  'help.html': ['edit-a-pdf', 'redact-a-pdf', 'data-studio', 'document-studio', 'notes-and-reminders', 'quirehut-computer-care', 'browser-and-writing-assistant'],
  'start.html': ['install-quirehut', 'compatibility', 'download-windows', 'download-macos', 'download-linux', 'check-the-download'],
  'limitations.html': ['spreadsheets', 'spreadsheets-document-previews-and-notes']
}
for (const [file, ids] of Object.entries(extraAnchors)) {
  const html = pages.get(file)
  for (const id of ids) {
    if (!html?.includes('id="' + id + '"')) throw new Error(`Missing preserved anchor #${id} on ${file}`)
  }
}

// Validate structured capability catalog integrity, 100% app tool coverage (origin/main), and search/platform regressions.
const seenCapIds = new Set()
const seenCapNames = new Set()
for (const cap of [...capabilities, ...unsupportedTopics]) {
  const capLabel = cap.name ?? cap.title
  if (!cap.id || !capLabel) throw new Error(`Missing id or name on catalog entry: ${JSON.stringify(cap)}`)
  if (seenCapIds.has(cap.id)) throw new Error(`Duplicate capability id: ${cap.id}`)
  if (seenCapNames.has(capLabel)) throw new Error(`Duplicate capability name: ${capLabel}`)
  seenCapIds.add(cap.id)
  seenCapNames.add(capLabel)
  const capUrl = new URL(href(cap.link), root)
  const capFile = decodeURIComponent(capUrl.pathname.slice(1)) || 'index.html'
  const capHash = decodeURIComponent(capUrl.hash.slice(1))
  const capHtml = pages.get(capFile)
  if (!capHtml || (capHash && !capHtml.includes('id="' + capHash + '"'))) {
    throw new Error(`Capability ${cap.id} links to missing destination ${cap.link}`)
  }
}

// Extract EVERY static + dynamic implemented tool name from apps/desktop registries and assert 100% discoverability!
const toolsSrc = readFileSync('../apps/desktop/src/lib/tools.ts', 'utf8')
const toolsBody = toolsSrc.slice(toolsSrc.indexOf('export const tools: Tool[] = ['))
const mediaSrc = readFileSync('../apps/desktop/src/lib/media.ts', 'utf8')
const appToolNames = new Set([
  ...[...toolsBody.matchAll(/^\s+name:\s*['"]([^'"]+)['"]/gm)].map(m => m[1]),
  ...[...toolsBody.matchAll(/^  (?:simple|office)\(\s*['"][^'"]+['"],\s*(?:(?:\[[^\]]+\]|\d+),\s*)?['"]([^'"]+)['"]/gm)].map(m => m[1]),
  ...[...toolsBody.matchAll(/^  images\(\s*['"][^'"]+['"],\s*(?:\d+,\s*)?['"][^'"]+['"],\s*['"]([^'"]+)['"]/gm)].map(m => 'PDF to ' + m[1]),
  'Convert and compress video', 'Convert and extract audio',
  'Split video', 'Split audio', 'Join videos', 'Join audio',
  ...[...mediaSrc.matchAll(/^\s+name:\s*['"]([^'"]+)['"]/gm)].map(m => m[1]),
  ...tools
])
const missingTools = []
for (const toolName of appToolNames) {
  const named = capabilities.some(item => [item.name, ...item.appTools ?? [], ...item.legacyAliases ?? [], ...item.keywords].some(name => normalizeText(name) === normalizeText(toolName)))
  if (!named || !searchCatalog({ query: toolName }).supported.length) missingTools.push(toolName)
}
if (missingTools.length) {
  throw new Error(`Feature Explorer is missing ${missingTools.length} implemented app tools: ${missingTools.join(', ')}`)
}

// The old name should still find the same tool and show the label used in the app.
for (const item of capabilities) {
  for (const [query, name] of Object.entries(item.renamed ?? {})) {
    const first = searchCatalog({ query }).supported[0]
    if (first?.id !== item.id || first.matchedTool !== name) throw new Error(`Searching "${query}" should show "${name}" in ${item.id}`)
  }
}

// The letters of a format inside other words are no question about it: comb-ine f-iles, enro-llm-ent.
for (const query of ['combine files', 'one file', 'merge into one file', 'online form', 'phone files', 'benefits form', 'calendar week', 'clear words', 'enrollment form', 'installment', 'spreadsheet summary', 'summary chart']) {
  const [notice] = searchCatalog({ query }).unsupportedNotices
  if (notice) throw new Error(`Searching “${query}” says: ${notice.title}`)
}
for (const [query, id] of [['join pdf', 'merge-split-pdf'], ['combine files', 'merge-split-pdf'], ['combine files into one pdf', 'merge-split-pdf'], ['delete pages', 'merge-split-pdf'], ['add signature', 'fill-sign-pdf'], ['crop video', 'video-audio-tools'], ['m4a', 'video-audio-tools'], ['blur face', 'compress-convert-image']]) {
  if (searchCatalog({ query }).supported[0]?.id !== id) throw new Error(`Searching “${query}” does not find ${id} first`)
}
const searchAssertions = [
  ['500kb', 'all', false, r => r.supported[0]?.id === 'compress-pdf' && r.supported[0]?.link === '/guides/pdfs#compress-a-pdf-to-500-kb', '500kb must find Compress PDF first'],
  ['7z', 'all', false, r => r.supported.length === 0 && r.unsupportedNotices.some(u => u.id === '7z-archives'), '7z must return 0 supported and an unsupported notice'],
  ['PDF to Word', 'all', false, r => r.supported[0]?.link === '/guides/pdfs#convert-pdfs-and-office', 'PDF to Word must open #convert-pdfs-and-office'],
  ['Word to PDF', 'all', false, r => r.supported[0]?.link === '/guides/pdfs#convert-pdfs-and-office', 'Word to PDF must open #convert-pdfs-and-office'],
  ['Excel to PDF', 'all', false, r => r.supported[0]?.link === '/guides/pdfs#convert-pdfs-and-office', 'Excel to PDF must open #convert-pdfs-and-office'],
  ['Protect PDF', 'all', false, r => r.supported[0]?.link === '/guides/pdfs#check-and-protect', 'Protect PDF must open #check-and-protect'],
  ['Password', 'all', false, r => r.supported[0]?.link === '/guides/pdfs#check-and-protect', 'Password must open #check-and-protect'],
  ['API Studio', 'all', false, r => r.supported[0]?.id === 'api-studio' && r.supported[0]?.link === '/developer-tools#api-studio', 'API Studio must be discoverable in latest suite'],
  ['computer sound', 'macos', false, r => r.supported.length === 0 && r.unavailableForPlatform.some(u => u.id === 'record-computer-audio'), 'computer sound on macOS must be flagged unavailable'],
  ['redact', 'all', false, r => r.supported[0]?.id === 'redact-pdf' && r.supported[0]?.link === '/guides/pdfs#redact-a-pdf', 'redact must open #redact-a-pdf'],
  ['print', 'all', false, r => r.supported[0]?.id === 'print-pdf' && !r.supported.some(c => c.id === 'ocr-scans'), 'print must exclude OCR'],
  ['JSON Studio', 'all', false, r => r.supported[0]?.id === 'json-studio', 'JSON Studio must be directly discoverable'],
  ['scanner', 'windows', false, r => r.supported.length === 0 && r.unavailableForPlatform.some(u => u.id === 'scan-from-device'), 'direct scanner on Windows must be flagged unavailable'],
  ['Spreadsheet Studio', 'all', false, r => r.supported[0]?.id === 'spreadsheet-studio' && r.supported[0]?.link === '/guides/spreadsheets#compare-spreadsheets-offline', 'Spreadsheet Studio must open spreadsheets guide'],
  ['Data Studio', 'all', false, r => r.supported[0]?.id === 'spreadsheet-studio', 'Legacy alias Data Studio must resolve to Spreadsheet Studio'],
  ['Document Studio', 'all', false, r => r.supported[0]?.id === 'document-studio' && r.supported[0]?.link === '/guides/documents#edit-word-document', 'Document Studio must open documents guide'],
  ['Notes & Reminders', 'all', false, r => r.supported[0]?.id === 'notes-reminders' && r.supported[0]?.link === '/guides/notes#local-notes', 'Notes & Reminders must open notes guide']
]
for (const [q, platform, releaseOnly, checkFn, msg] of searchAssertions) {
  const res = searchCatalog({ query: q, platform, category: 'all', releaseOnly })
  if (!checkFn(res)) throw new Error(`Feature search regression failed: ${msg}`)
}
// Whether something can be downloaded depends only on the version in release-assets.json. Fixed versions keep
// these checks true for every later release.
const planned = {
  ...capabilities.find(item => item.id === 'api-studio'), id: 'made-up', name: 'Made-up Studio',
  appTools: ['Made-up Studio'], legacyAliases: [], keywords: ['made up'], minVersion: '99.0.0'
}
const availability = [
  // [version of the download, what is looked for, in the download, version it needs]
  ['1.1.0', 'API Studio', false, '1.3.0'],
  ['1.1.0', 'Compress PDF', true, null],
  ['1.7.0', 'PDF Studio', false, '1.8.0'],
  ['1.8.0', 'PDF Studio', true, null],
  ['1.9.0', 'Image Studio', false, '1.10.0'],
  ['1.10.0', 'Image Studio', true, null],
  ['1.9.0', 'Video Studio', false, '1.10.0'],
  ['1.10.0', 'Video Studio', true, null],
  ['1.9.0', 'Audio Studio', false, '1.10.0'],
  ['1.10.0', 'Audio Studio', true, null],
  ['1.2.9', 'Document Studio', false, '1.3.0'],
  ['1.3.0', 'API Studio', true, null],
  ['1.3.0', 'Document Studio', true, null],
  ['1.3.0', 'Notes & Reminders', true, null],
  ['1.3.0', 'Spreadsheet Studio', true, null],
  ['1.10.0', 'API Studio', true, null],
  ['2.0.0', 'API Studio', true, null],
  ['2.0.0', 'Made-up Studio', false, '99.0.0'],
  ['99.0.0', 'Made-up Studio', true, null]
]
for (const [version, query, there, needs] of availability) {
  const items = [...capabilities, planned]
  const all = searchCatalog({ query, version, items }).supported[0]
  const only = searchCatalog({ query, version, items, releaseOnly: true })
  const said = version + ' and ' + query
  if (!all || all.inCurrentRelease !== there || all.requiresVersion !== needs) throw new Error('Wrong availability for ' + said)
  if (there ? only.supported[0]?.id !== all.id : only.supported.some(item => item.id === all.id) || only.upcomingMatches[0]?.id !== all.id) {
    throw new Error('The filter for the download is wrong for ' + said)
  }
}
for (const cap of capabilities) {
  if (cap.minVersion && !/^\d+\.\d+\.\d+$/.test(cap.minVersion)) throw new Error('Unusual minVersion of ' + cap.id)
  const shown = searchCatalog({ query: cap.name }).supported.find(item => item.id === cap.id)
  if (!shown || shown.inCurrentRelease !== isInRelease(cap.minVersion) || Boolean(shown.requiresVersion) === isInRelease(cap.minVersion)) {
    throw new Error('Published and unpublished are mixed up for ' + cap.id)
  }
}

// Which version is current, or still to come, may only come from release-assets.json. Written by hand it is
// wrong after the next release, as in "Upcoming in 1.3.0" when 1.3.0 is out. This never depends on the
// present version, so a new release can't break it. History such as "New in 1.3.0" is fine.
const status = String.raw`(?:current(?:ly)?|latest|newest|upcoming|coming(?: soon)?|arriv(?:es?|ing)|in development|planned|not yet|not available|requires?|included in|ships? in|available in|describes?|is out|new version|released|preview|download)`
// Only versions of QuireHut count, not those of the parts it uses.
const own = [...readFileSync('../CHANGELOG.md', 'utf8').matchAll(/^## (\d+\.\d+\.\d+)/gm)].map(match => match[1])
for (const version of ['1.1.0', '1.3.0']) if (!own.includes(version)) throw new Error('CHANGELOG.md does not list ' + version)
// A version that does not exist yet counts when the text calls it a version.
const number = `\\*{0,2}(?:v?(?:${own.join('|').replaceAll('.', '\\.')})|v\\d+\\.\\d+\\.\\d+|version \\d+\\.\\d+\\.\\d+)\\b`
const byHand = new RegExp(`\\b${status}\\b[^.\\n|]{0,40}?(?<![\\w.])${number}|(?<![\\w.])${number}[^.\\n|]{0,40}?\\b${status}\\b`, 'i')
for (const text of ['Upcoming in version 1.3.0', 'the current **v1.1.0** release', 'Requires 1.3.0', '1.3.0 is in development', 'Included in **v1.1.0**', 'This guide describes version 1.3.0', 'This is coming in version 9.4.0', 'The new version 1.3.0 is out now']) {
  if (!byHand.test(text)) throw new Error('The check for hand-written release status misses: ' + text)
}
for (const text of ['## New in 1.3.0', 'Fixed in 1.3.1', 'The work on 1.2.0 was never published']) {
  if (byHand.test(text)) throw new Error('The check for hand-written release status refuses: ' + text)
}
const theme = readdirSync('.vitepress/theme').filter(name => /\.(?:vue|js)$/.test(name)).map(name => '.vitepress/theme/' + name)
const handWritten = ['../README.md', '.vitepress/metadata.mjs', ...theme, ...[...everyday, ...technical, 'index'].map(name => name + '.md')]
for (const name of new Set(handWritten)) {
  let fenced = false
  readFileSync(name, 'utf8').split('\n').forEach((line, i) => {
    if (line.startsWith('```')) fenced = !fenced
    if (fenced) return
    // Addresses, code and the version a notice waits for are not statements.
    const prose = line.replace(/\]\([^)]*\)/g, ']').replace(/https?:\S+/g, '').replace(/<AvailabilityNotice\b[^>]*>/g, '').replace(/\{#[^}]*\}/g, '').replace(/minVersion: '[^']*'/g, '')
    const found = prose.match(byHand)
    if (found) throw new Error(`${name}:${i + 1} says by hand “${found[0].trim()}”. Use minVersion or <AvailabilityNotice min="…" /> instead (docs/developers.md)`)
  })
}
// A notice that can no longer show is left over.
const notes = pages.get('whats-new.html')
for (const [, version] of readFileSync('whats-new.md', 'utf8').matchAll(/<AvailabilityNotice min="([^"]+)"/g)) {
  if (notes.includes('comes with version ' + version) === isInRelease(version)) throw new Error('What’s new is wrong about ' + version)
}
if (!new RegExp('<strong[^>]*>v' + CURRENT_VERSION.replaceAll('.', '\\.') + '</strong> is the current download').test(notes)) throw new Error('What’s new does not name the present download')
console.log('Verified release status for', availability.length, 'version and feature pairs, and no hand-written status')
console.log('Verified', historicalChecked, 'historical anchors,', appToolNames.size, 'implemented app tools (100% coverage),', capabilities.length + unsupportedTopics.length, 'catalog entries and', searchAssertions.length, 'feature search regression checks')
// Verify every top-level section overview is reachable in desktop navigation and wired in mobile navigation.
const homeHtml = pages.get('index.html')
// The logo is square on every page, so it can't look squeezed.
for (const [file, html] of pages) {
  for (const [img] of html.matchAll(/<img\b[^>]*quirehut\.png[^>]*>/g)) {
    if (img.match(/\swidth="(\d+)"/)?.[1] !== img.match(/\sheight="(\d+)"/)?.[1]) throw new Error('The logo is not square in ' + file)
  }
}
const desktopNav = homeHtml.match(/<nav class="q-nav"[^>]*>.*?<\/nav>/s)?.[0] ?? ''
const navScreenSource = readFileSync('.vitepress/theme/NavScreen.vue', 'utf8')
if (!navScreenSource.includes('href(section.link)')) {
  throw new Error('NavScreen.vue must render direct links to each section overview (section.link)')
}
for (const section of sections) {
  const targetHref = href(section.link)
  if (!desktopNav.includes('href="' + targetHref + '"')) {
    throw new Error(`Desktop navigation is missing section overview link ${targetHref}`)
  }
}
console.log('Verified guides, search aliases, preserved anchors and mobile nav for', tools.length, 'Developer Tools and', sections.length, 'sections')

// Compare crawlable HTML with the actual sitemap, independently of the generator.
const sitemap = readFileSync(join(dist, 'sitemap.xml'), 'utf8')
const urls = [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map(match => match[1])
const titles = new Set()
const descriptions = new Set()
for (const [file, html] of pages) {
  const head = html.split('</head>')[0]
  if (file === '404.html') {
    if (!head.includes('name="robots" content="noindex"')) throw new Error('Indexable error page')
    continue
  }
  const url = new URL(file === 'index.html' ? '' : file, root).href
  const title = head.match(/<title>(.+?)<\/title>/)?.[1]
  const description = head.match(/<meta name="description" content="(.+?)">/)?.[1]
  if (!title || !description || titles.has(title) || descriptions.has(description)) {
    throw new Error('Missing or repeated title or description in ' + file)
  }
  titles.add(title)
  descriptions.add(description)
  if (!urls.includes(url) || head.includes('noindex') ||
      !head.includes('rel="canonical" href="' + url + '"') ||
      !head.includes('property="og:url" content="' + url + '"') ||
      !head.includes('property="og:title" content="' + title + '"') ||
      !head.includes('property="og:description" content="' + description + '"') ||
      !head.includes('property="og:image" content="' + root + 'preview.jpg"') ||
      !files.has('preview.jpg')) {
    throw new Error('Invalid sitemap or sharing metadata for ' + file)
  }
  if (html.match(/<h1[ >]/g)?.length !== 1) throw new Error('Expected one main heading in ' + file)
}
if (urls.length !== titles.size) throw new Error('Unexpected or repeated sitemap URL')

const releaseAssets = JSON.parse(readFileSync('.vitepress/release-assets.json', 'utf8'))
const expectedAssets = [
  'QuireHut-windows-x64-setup.exe',
  'QuireHut-macos-apple-silicon.dmg',
  'QuireHut-macos-intel.dmg',
  'QuireHut-linux-x64.AppImage'
]
// One file for each system is offered. The others of a release are for updates and older installations.
for (const name of ['QuireHut-linux-x64.deb', 'QuireHut-linux-x64-setup.tar.gz', 'QuireHut-windows-x64-standard-setup.exe']) {
  if (pages.get('start.html').includes('/latest/download/' + name)) throw new Error('A second choice for one system: ' + name)
}
if (Object.keys(releaseAssets.assets ?? {}).length !== expectedAssets.length) throw new Error('Unexpected file in release-assets.json')
if (!/^v\d+\.\d+\.\d+$/.test(releaseAssets.tag) || releaseAssets.tag !== 'v' + releaseAssets.version ||
    !/^\d{4}-\d{2}-\d{2}$/.test(releaseAssets.publishedAt)) {
  throw new Error('Invalid version or date in release-assets.json')
}
for (const name of expectedAssets) {
  const asset = releaseAssets.assets?.[name]
  if (!asset || asset.filename !== name || !Number.isSafeInteger(asset.bytes) || asset.bytes <= 0) {
    throw new Error('Invalid release asset entry for ' + name)
  }
  const expectedSize = Math.max(1, Math.round(asset.bytes / 1_000_000)) + ' MB'
  if (asset.size !== expectedSize) {
    throw new Error('Expected ' + name + ' size ' + expectedSize + ', got ' + asset.size)
  }
}

const app = JSON.parse(pages.get('index.html').match(/<script type="application\/ld\+json">(.+?)<\/script>/)?.[1])
if (app['@type'] !== 'SoftwareApplication' || app.name !== 'QuireHut' ||
    app.url !== root.href || app.downloadUrl !== root + 'start.html' || app.offers.price !== 0 ||
    app.operatingSystem !== 'Windows, macOS, Linux' || app.softwareVersion !== releaseAssets.version) {
  throw new Error('Invalid application details on the home page')
}

const startHtml = pages.get('start.html')
const releases = 'https://github.com/golam-sorwar/QuireHut/releases/'
if (releaseAssets.releaseUrl !== releases + 'tag/' + releaseAssets.tag ||
    releaseAssets.latestUrl !== releases + 'latest' ||
    releaseAssets.checksumsUrl !== releases + 'latest/download/SHA256SUMS.txt' ||
    !startHtml.includes('href="' + releaseAssets.releaseUrl + '"') ||
    !startHtml.includes('href="' + releaseAssets.checksumsUrl + '"') ||
    !startHtml.includes('>' + releaseAssets.tag + '</span>') ||
    !new RegExp(`Published <time datetime="${releaseAssets.publishedAt}"[^>]*>${longDate(releaseAssets.publishedAt)}</time>`).test(startHtml)) {
  throw new Error('The download page and release metadata disagree')
}
const anchors = [...startHtml.matchAll(/<a\s([^>]+)>(.*?)<\/a>/gs)]
const labels = new Set()
for (const name of expectedAssets) {
  const link = releases + 'latest/download/' + name
  const entries = anchors.filter(([, attributes]) => attributes.includes('href="' + link + '"'))
  if (entries.length !== 1) throw new Error('Expected one download for ' + name)
  const [, attributes, body] = entries[0]
  const label = plain(attributes.match(/\baria-label="([^"]+)"/)?.[1])
  const text = plain(body.replace(/<[^>]+>/g, ' '))
  const size = releaseAssets.assets[name].size
  const spoken = label.replace('(' + size + ')', size)
  if (!text.startsWith('Download ') || !text.endsWith(' ' + size) || !spoken.startsWith(text) ||
      labels.has(label) || /(?:^|\s)(?:aria-hidden="true"|tabindex="-1")/.test(attributes)) {
    throw new Error('Check the accessible name, size and keyboard access for ' + name)
  }
  labels.add(label)
}
if (!startHtml.includes('download-safety.html')) throw new Error('Missing download-safety.html link on start.html')
for (const anchor of ['download-windows', 'download-macos', 'download-linux']) {
  if (!startHtml.includes('id="' + anchor + '"') || !startHtml.includes('href="#' + anchor + '"')) {
    throw new Error('Missing platform jump anchor #' + anchor + ' on start.html')
  }
}

const safetyHtml = pages.get('download-safety.html')
if (!safetyHtml) throw new Error('Missing download-safety.html')
for (const secret of [
  'APPLE_CERTIFICATE', 'TAURI_SIGNING_PRIVATE_KEY', 'APPLE_PASSWORD',
  'APPLE_ID', 'APPLE_TEAM_ID', 'APPLE_CERTIFICATE_PASSWORD'
]) {
  if (safetyHtml.includes(secret)) throw new Error('Secret name leaked on download-safety.html: ' + secret)
}
const publicEmail = 'info@golamsorwar.com'
const publicMailto = 'mailto:' + publicEmail
for (const name of ['start.html', 'download-safety.html', 'troubleshooting.html', 'index.html']) {
  const html = pages.get(name)
  if (!html || !html.includes(publicEmail) || !html.includes('href="' + publicMailto + '"')) {
    throw new Error('Missing public support email link on ' + name)
  }
}
for (const [file, html] of pages) {
  for (const [found] of html.matchAll(/mailto:[^"'\s<>)]+/gi)) {
    if (found.toLowerCase() !== publicMailto) {
      throw new Error('Unexpected mailto link in ' + file + ': ' + found)
    }
  }
}
console.log('Verified', urls.length, 'sitemap entries, page metadata, application details, release assets, download links, safety page and support email links')

// People who only want to work with a file should never meet the inside of the application.
const inside = /\b(crates|apps)\/|\bcargo\b|quirehut-cli|\bSMTP\b|\bAPI\b|\bloopback\b|\b[MG]iB\b|127\.0\.0\.1|\bworker\b|\bnode scripts\b|\bcodecs?\b|\bSQLite\b/
for (const name of everyday) {
  readFileSync(name + '.md', 'utf8').split('\n').forEach((line, i) => {
    // The address of a link is not prose. API Studio is the name people see in the app; API alone stays refused.
    const found = line.replace(/\]\([^)]*\)/g, ']').replace(/\bAPI Studio\b/g, '').match(inside)
    if (found) {
      throw new Error(name + '.md:' + (i + 1) + ' says “' + found[0] + '”. Move technical details to a technical page (see audience.mjs)')
    }
  })
}
for (const file of pages.keys()) {
  const name = file.replace('.html', '')
  if (name !== '404' && everyday.includes(name) === technical.includes(name)) throw new Error('Choose the readers of ' + file + ' in audience.mjs')
}
for (const item of [...capabilities.filter(item => item.category !== 'dev'), ...unsupportedTopics, ...platformSupport]) {
  // What stands on the cards. Keywords may be technical, because people search for them.
  const { keywords, legacyAliases, ...shown } = item
  const found = JSON.stringify(shown).replace(/\bAPI Studio\b/g, '').match(new RegExp(inside.source + '|\\b(?:AcroForm|FFmpeg)\\b'))
  if (found) throw new Error(`catalog.js, ${item.id} says “${found[0]}”. Use a word that people know`)
}
console.log('Verified plain words on', everyday.length, 'everyday pages, apart from', technical.length, 'technical pages')
