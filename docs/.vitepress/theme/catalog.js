// Verified feature and platform inventory for the QuireHut website.
// Distinguishes features shipped in the current public release from features in development.
import release from '../release-assets.json'

export const CURRENT_RELEASE = release.tag
export const CURRENT_VERSION = release.version
export const UPCOMING_VERSION = '1.3.0'

export const categories = [
  { id: 'all', label: 'All features' },
  { id: 'pdf', label: 'PDFs & forms' },
  { id: 'images', label: 'Pictures & scans' },
  { id: 'data', label: 'Spreadsheets & data' },
  { id: 'markdown', label: 'Markdown' },
  { id: 'media', label: 'Video, audio & capture' },
  { id: 'care', label: 'Computer Care' },
  { id: 'files', label: 'Files & automation' },
  { id: 'dev', label: 'Developer tools' }
]

export const fileTypes = [
  { id: 'all', label: 'Any file type' },
  { id: 'pdf', label: 'PDF' },
  { id: 'image', label: 'Photos & scans' },
  { id: 'spreadsheet', label: 'CSV / Excel' },
  { id: 'markdown', label: 'Markdown' },
  { id: 'media', label: 'Video & audio' },
  { id: 'files', label: 'Folders & archives' },
  { id: 'dev', label: 'Code, logs & mail' }
]

export const platformFilters = [
  { id: 'all', label: 'All systems' },
  { id: 'windows', label: 'Windows' },
  { id: 'macos', label: 'macOS' },
  { id: 'linux', label: 'Linux' }
]

// Shipped features verified against the v1.1.0 release tag.
export const features = [
  {
    id: 'edit-pdf',
    name: 'Edit PDF',
    aliases: ['rewrite paragraph', 'text', 'pages', 'add text', 'highlight', 'comment', 'annotate'],
    category: 'pdf',
    fileTypes: ['pdf'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'pdf',
    path: 'Home → Open files… → Edit',
    summary: 'Rewrite paragraphs in place, add text or pictures, highlight, comment and reorder pages while keeping your original untouched.',
    exception: 'Vertical writing cannot be edited; tables edit one cell at a time.',
    link: '/help#edit-a-pdf'
  },
  {
    id: 'compress-pdf',
    name: 'Compress PDF',
    aliases: ['500 kb', 'shrink pdf', 'smaller pdf', 'upload limit', 'size limit'],
    category: 'pdf',
    fileTypes: ['pdf'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'pdf',
    path: 'All tools → Compress PDF',
    summary: 'Shrink a PDF to a custom target size such as 500 KB, inspect what makes it large, and compare pages at 200% zoom before saving.',
    exception: 'If selectable text cannot fit a tiny limit, rebuilding pages as images removes links and form fields.',
    link: '/tools#compress-a-pdf-to-500-kb'
  },
  {
    id: 'fill-sign-pdf',
    name: 'Fill & Sign PDF',
    aliases: ['fill form', 'signature', 'sign', 'certificate', 'build form', 'fill copies', 'form data'],
    category: 'pdf',
    fileTypes: ['pdf', 'spreadsheet'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'sign',
    path: 'Open PDF → Fill & Sign',
    summary: 'Complete fillable forms, add a visual signature or sign with a certificate (.p12/.pfx), and fill many form copies from a CSV.',
    exception: 'XFA forms cannot be filled. Digital signing uses certificate files rather than system keychains.',
    link: '/tools#fill-and-sign-a-pdf'
  },
  {
    id: 'merge-organise-pdf',
    name: 'Merge, split & organise PDFs',
    aliases: ['merge', 'split', 'extract', 'rotate', 'crop', 'watermark', 'page numbers', 'flatten', 'repair', 'front and back'],
    category: 'pdf',
    fileTypes: ['pdf'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'layers',
    path: 'All tools → Merge / Organise pages',
    summary: 'Combine multiple PDFs, split or extract pages, rotate, crop, add page numbers or watermarks, flatten forms and repair damaged PDFs.',
    exception: 'Digital signatures on originals do not authenticate a newly combined file.',
    link: '/tools#merge-pdfs'
  },
  {
    id: 'pdf-tables-office',
    name: 'PDF to Excel, Word & PowerPoint',
    aliases: ['bank statement', 'choose tables', 'pdf to excel', 'pdf to word', 'pdf to csv', 'office to pdf', 'pdf/a'],
    category: 'pdf',
    fileTypes: ['pdf', 'spreadsheet'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'table',
    path: 'All tools → Choose tables in a PDF / PDF to Excel',
    summary: 'Extract tables and bank statements to Excel or CSV, convert PDFs to Word or PowerPoint, and convert Office files or save PDF/A-2b.',
    exception: 'Older .doc/.xls/.ppt/.odp files need LibreOffice installed. Check the To check sheet for uncertain cells.',
    link: '/tools#convert-a-pdf-table-to-excel'
  },
  {
    id: 'redact-protect-pdf',
    name: 'Redact, protect & check documents',
    aliases: ['redact', 'find and redact', 'password', 'clean before sharing', 'sanitise', 'compare documents', 'check document'],
    category: 'pdf',
    fileTypes: ['pdf', 'image'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'shield',
    path: 'Open PDF → Redact / Protect',
    summary: 'Permanently remove sensitive text by rebuilding redacted pages as images, encrypt with a password, inspect hidden text and compare versions.',
    exception: 'Redacted pages become pictures (you can re-run OCR afterwards). Forgotten passwords cannot be recovered.',
    link: '/help#passwords-and-signatures'
  },
  {
    id: 'translate-ask-pdf',
    name: 'Translate, Key sentences & Ask a document',
    aliases: ['translate', 'key sentences', 'ask a document', 'offline models', 'language'],
    category: 'pdf',
    fileTypes: ['pdf', 'markdown'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'book',
    path: 'All tools → Translate / Ask a document',
    summary: 'Quote matching passages with page numbers without any AI model, or translate documents offline after adding optional language models.',
    exception: 'Optional translation models must be added offline; translations are not for legal or medical reliance.',
    link: '/models'
  },
  {
    id: 'resize-compress-image',
    name: 'Resize, compress & convert pictures',
    aliases: ['resize image', 'compress image', 'id photo', '600x600', '200 kb', 'crop', 'rotate', 'adjust', 'watermark', 'remove photo details', 'contact sheet'],
    category: 'images',
    fileTypes: ['image'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'image',
    path: 'All tools → Resize image / Compress image',
    summary: 'Resize to exact pixels or ready-made ID photo sizes, target a file size limit, convert between JPG, PNG, WebP, AVIF and TIFF, and strip photo details.',
    exception: 'Camera RAW is unsupported; HEIC reading on macOS and Windows depends on system support.',
    link: '/tools#resize-an-image'
  },
  {
    id: 'background-enlarge-image',
    name: 'Remove background & enlarge pictures',
    aliases: ['remove background', 'cutout', 'green screen', 'enlarge', 'restore', 'upscale'],
    category: 'images',
    fileTypes: ['image'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'image',
    path: 'All tools → Remove background / Enlarge and restore',
    summary: 'Cut out a subject locally with the built-in background model and touch-up brush, or enlarge low-resolution photos with an optional local model.',
    exception: 'Enlarging invents fine detail (not for ID photos or evidence) and needs an optional local model.',
    link: '/help#change-the-background-of-a-picture'
  },
  {
    id: 'ocr-scans',
    name: 'Recognise text (OCR) & straighten scans',
    aliases: ['ocr', 'searchable pdf', 'recognise text', 'check recognised text', 'straighten', 'phone photo', 'clean up scans'],
    category: 'images',
    fileTypes: ['pdf', 'image'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'scan',
    path: 'All tools → Recognise text / Straighten a page photo',
    summary: 'Make scanned PDFs searchable with 60 bundled languages, straighten photographed pages, clean punch holes and review uncertain words.',
    exception: 'Works for printed text, not handwriting. Rarer languages can be added offline in Settings.',
    link: '/tools#make-a-scan-searchable'
  },
  {
    id: 'scan-device',
    name: 'Scan from a device',
    aliases: ['scanner', 'sane', 'id card', 'receipts', 'book scan', 'feeder', 'duplex'],
    category: 'images',
    fileTypes: ['pdf', 'image'],
    platforms: ['macos', 'linux'],
    icon: 'scan',
    path: 'All tools → Scan from a device',
    summary: 'Scan documents, two-sided ID cards, receipts and books directly from a connected local scanner to PDF, searchable PDF or images.',
    exception: 'macOS and Linux (requires SANE) only. On Windows, scan with your scanner app and open the file in QuireHut.',
    link: '/help#scan-from-a-device'
  },
  {
    id: 'print-documents',
    name: 'Print & booklet presets',
    aliases: ['print', 'booklet', 'poster', 'two-sided', 'duplex', 'queue'],
    category: 'pdf',
    fileTypes: ['pdf'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'layers',
    path: 'Open PDF → Print',
    summary: 'Print with booklet, poster or manual two-sided presets, hide form values if needed, and queue several documents with proof copies.',
    exception: 'Windows and system dialogs print pages as pictures; physical printer testing is still limited.',
    link: '/help#print'
  },
  {
    id: 'data-studio',
    name: 'Data Studio (compare & clean tables)',
    aliases: ['spreadsheet studio', 'compare spreadsheets', 'csv', 'excel', 'reconcile', 'payments', 'orders', 'filter', 'join', 'transform'],
    category: 'data',
    fileTypes: ['spreadsheet'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'table',
    path: 'Home → Data Studio (Spreadsheet Studio in upcoming 1.3.0)',
    summary: 'Match two spreadsheets by a key such as order number, spot missing or changed rows, clean and join tables, and export Excel or CSV reports.',
    exception: 'In v1.1.0 this tool is named Data Studio and focuses on comparing, cleaning and joining tables. Full cell editing arrives in 1.3.0.',
    link: '/tools#data-studio'
  },
  {
    id: 'markdown-studio',
    name: 'Markdown Studio & PDF publishing',
    aliases: ['markdown', 'md to pdf', 'mermaid', 'diagrams', 'charts', 'report', 'docx', 'html'],
    category: 'markdown',
    fileTypes: ['markdown', 'pdf'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'text',
    path: 'Home → Markdown Studio / Markdown to PDF',
    summary: 'Write Markdown beside a live preview with tables, math formulas and diagrams, then publish to tagged PDF, Word, HTML or page images.',
    exception: 'Remote images are never fetched; only local files you allow are included.',
    link: '/tools#markdown-studio'
  },
  {
    id: 'capture-record',
    name: 'Capture screenshots & record screen',
    aliases: ['screenshot', 'screen recorder', 'record sound', 'computer audio', 'microphone', 'scrolling screenshot', 'eyedropper', 'measure'],
    category: 'media',
    fileTypes: ['image', 'media'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'record',
    path: 'All tools → Capture and record',
    summary: 'Take area, window, display or guided scrolling screenshots, inspect colours and pixels, and record your screen with microphone audio.',
    exception: 'Computer sound and region-only recording are Windows-only (untested on real hardware). Linux needs GStreamer bad + libav plug-ins and Repair before editing.',
    link: '/tools#capture-and-media'
  },
  {
    id: 'video-audio-tools',
    name: 'Video & audio tools',
    aliases: ['convert video', 'extract audio', 'cut video', 'trim', 'split', 'join', 'subtitles', 'watermark video', 'green screen', 'repair media', 'mp4', 'mp3', 'webm'],
    category: 'media',
    fileTypes: ['media'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'media',
    path: 'All tools → Video Tools / Audio Tools',
    summary: 'Convert, compress, cut, split and join videos or songs, extract soundtracks, manage subtitles, replace a green screen and repair damaged clips.',
    exception: 'HEVC phone videos can be copied with Original or have audio extracted, but cannot be transcoded or trimmed yet.',
    link: '/tools#convert-video-or-extract-audio'
  },
  {
    id: 'computer-care',
    name: 'QuireHut Computer Care',
    aliases: ['disk space', 'hidden space', 'clean caches', 'duplicates', 'similar photos', 'tidy downloads', 'apps', 'startup', 'recovery', 'safety net', 'system care'],
    category: 'care',
    fileTypes: ['files', 'image'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'gauge',
    path: 'Home → Computer Care',
    summary: 'Map disk usage and hidden space, find exact file copies or similar photos, tidy Downloads, review apps and caches, and undo moves in Safety Net.',
    exception: 'Moves go to Recovery on the same drive first and free no space until you confirm cache deletion. Never deletes personal files silently.',
    link: '/tools#quirehut-computer-care'
  },
  {
    id: 'files-batch-automation',
    name: 'Files, batch jobs & recipes',
    aliases: ['batch', 'recipes', 'folder rules', 'rename', 'compare folders', 'sync', 'zip', 'tar', 'copy files safely', 'prepare for upload'],
    category: 'files',
    fileTypes: ['files', 'pdf', 'image'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'layers',
    path: 'All tools → Files / Batch and recipes / Copy files safely',
    summary: 'Preview bulk renames, compare and sync folders, pack ZIP/TAR archives, copy cards with read-back verification, and run repeatable batches or upload checks.',
    exception: '7z archives are not supported. Folder rules run only while QuireHut is open.',
    link: '/tools#files-and-automation'
  },
  {
    id: 'developer-tools',
    name: 'Developer Tools (8 utilities in v1.1.0)',
    aliases: ['json studio', 'text encoding', 'base64', 'logs', 'env compare', 'har', 'jwt', 'email sandbox', 'smtp', 'qr', 'barcode', 'labels', 'regex', 'uuid', 'cron', 'html preview'],
    category: 'dev',
    fileTypes: ['dev'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'code',
    path: 'All tools → Developer Tools',
    summary: 'Explore and compare JSON, inspect logs and .env files with secret masking, decode JWT/HAR, preview HTML, generate QR/barcode PDF labels and catch local test mail.',
    exception: 'Email Sandbox listens on this computer only and never sends real email. API Studio is coming in 1.3.0.',
    link: '/developer-tools'
  },
  {
    id: 'cli-automation',
    name: 'Command line automation',
    aliases: ['cli', 'quirehut-cli', 'terminal', 'script', 'headless', 'automate'],
    category: 'dev',
    fileTypes: ['dev', 'pdf', 'image', 'markdown', 'spreadsheet'],
    platforms: ['windows', 'macos', 'linux'],
    icon: 'terminal',
    path: 'Installed beside the app (in PATH after .deb install)',
    summary: 'Run PDF compression, image resizing, OCR, Markdown export, table comparison, safe copies, recipes and temporary mail capture from scripts.',
    exception: 'Always runs locally. Local API project runs are coming in 1.3.0.',
    link: '/cli'
  }
]

// Features present on main (1.3.0 in development) — NOT yet in the downloadable v1.1.0 installers.
export const upcomingFeatures = [
  {
    id: 'spreadsheet-studio-130',
    name: 'Spreadsheet Studio (full editing)',
    icon: 'table',
    summary: 'Renames Data Studio and adds direct cell editing, Excel formulas, charts, slicers, saved views, tables and print layout.',
    link: '/help#data-studio'
  },
  {
    id: 'document-studio-130',
    name: 'Document Studio',
    icon: 'text',
    summary: 'Edit Word (.docx) copies with live page breaks, margin ruler, headers, footers, mail-merge letters and PDF preview.',
    link: '/help#document-studio'
  },
  {
    id: 'notes-reminders-130',
    name: 'Notes & Reminders',
    icon: 'book',
    summary: 'Keep Markdown notes in a folder you choose with checklists, calendar/board views, version history and local reminders.',
    link: '/help#notes-and-reminders'
  },
  {
    id: 'api-studio-130',
    name: 'API Studio',
    icon: 'code',
    summary: 'Build and run local mock servers, catch webhooks, import collections, and send opt-in requests to other servers.',
    link: '/developer-tools#api-studio'
  },
  {
    id: 'browser-writing-130',
    name: 'Browser & Writing Assistant',
    icon: 'globe',
    summary: 'Separate window with script-free Reader Mode, optional local Ollama writing helper, and a Linux source-build preview for interactive tabs.',
    link: '/help#browser-and-writing-assistant'
  }
]

// Verified platform matrix for "Does this work on my computer?"
export const platformSupport = [
  {
    id: 'windows',
    name: 'Windows',
    anchor: '#download-windows',
    os: 'Windows 10 or 11',
    cpu: '64-bit Intel or AMD (x64)',
    packages: release.assets['QuireHut-windows-x64-standard-setup.exe']
      ? 'Standard (.exe, needs WebView2) or Full offline (.exe)'
      : 'Full offline installer (.exe, ' + (release.assets['QuireHut-windows-x64-setup.exe']?.size || '') + ')',
    extras: 'No extra software needed for PDFs, images, OCR (60 languages), video or audio. LibreOffice optional for .doc/.xls/.ppt.',
    permissions: 'SmartScreen warns until code-signed (verify checksum first). Microphone/screen prompt when recording.',
    differences: 'Screen region & computer sound recording offered in code (untested on real hardware). Direct hardware scanning is not available yet — scan with your scanner app and open the file. HEIC depends on OS support.'
  },
  {
    id: 'macos',
    name: 'macOS',
    anchor: '#download-macos',
    os: 'macOS 12 Monterey or later',
    cpu: 'Apple silicon (M1+) or Intel (separate .dmg downloads)',
    packages: `Apple silicon (.dmg, ${release.assets['QuireHut-macos-apple-silicon.dmg']?.size || ''}) or Intel (.dmg, ${release.assets['QuireHut-macos-intel.dmg']?.size || ''})`,
    extras: 'Built-in tools included. LibreOffice optional for older Office files. Check Apple menu → About This Mac for your chip.',
    permissions: 'Gatekeeper warns until notarised (verify checksum, then Privacy & Security → Open Anyway). Screen, Microphone and Computer Care folder access controlled in System Settings.',
    differences: 'Native live Area/Window/Display screenshots and direct scanner support. Recording computer sound or a screen region alone is not available. HEIC depends on OS support.'
  },
  {
    id: 'linux',
    name: 'Linux',
    anchor: '#download-linux',
    os: 'Ubuntu 24.04+, Debian 13+, or other recent 64-bit Linux',
    cpu: '64-bit Intel or AMD (x64)',
    packages: `Debian package (.deb, ${release.assets['QuireHut-linux-x64.deb']?.size || ''}), AppImage (${release.assets['QuireHut-linux-x64.AppImage']?.size || ''}), or optional graphical setup (.tar.gz, ${release.assets['QuireHut-linux-x64-setup.tar.gz']?.size || ''})`,
    extras: 'Optional setup archive needs GTK 3 and Python 3 (PyGObject). Direct scanning needs SANE. Screen recording needs GStreamer “bad” and “libav” plug-ins.',
    permissions: 'AppImage needs execute permission in Properties. Desktop portal prompts for screen sharing.',
    differences: 'Most hands-on testing so far. HEIC reading built in. Screen recordings need Repair in QuireHut before editing; computer sound and region-only recording are not available.'
  }
]
