// Single structured source of truth for QuireHut release metadata, individual capabilities,
// per-platform availability, upcoming previews and unsupported topics.
import release from '../release-assets.json' with { type: 'json' }

export const CURRENT_RELEASE = release.tag
export const CURRENT_VERSION = release.version
export const PUBLISHED_AT = release.publishedAt
export const UPCOMING_VERSION = '1.3.0'
export const HAS_WINDOWS_STANDARD = Boolean(release.assets?.['QuireHut-windows-x64-standard-setup.exe'])
export const HAS_LINUX_SETUP = Boolean(release.assets?.['QuireHut-linux-x64-setup.tar.gz'])

export const categories = [
  { id: 'all', label: 'All features' },
  { id: 'pdf', label: 'PDFs & forms' },
  { id: 'images', label: 'Pictures & scans' },
  { id: 'data', label: 'Data & spreadsheets' },
  { id: 'markdown', label: 'Markdown' },
  { id: 'media', label: 'Video, audio & capture' },
  { id: 'care', label: 'Computer Care' },
  { id: 'files', label: 'Files & batch' },
  { id: 'dev', label: 'Developer tools' }
]

export const platformFilters = [
  { id: 'all', label: 'All systems' },
  { id: 'windows', label: 'Windows' },
  { id: 'macos', label: 'macOS' },
  { id: 'linux', label: 'Linux' }
]

const ALL_OS = { windows: 'supported', macos: 'supported', linux: 'supported' }

// Granular capabilities verified against the v1.1.0 release tag (4b398c3d) and main (1.3.0 in development).
// IMPORTANT: `keywords` must contain ONLY positive capability terms — never limitation prose.
export const capabilities = [
  // --- PDFs & forms ---
  {
    id: 'compress-pdf',
    name: 'Compress PDF',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'pdf',
    path: 'All tools → Compress PDF',
    summary: 'Shrink a PDF toward a custom target size such as 500 KB and compare small print at 200% zoom.',
    inputsOutputs: 'PDF → smaller PDF copy',
    offlineNote: '100% offline',
    limitation: 'If selectable text cannot fit a tiny limit, rebuilding pages as images removes links and form fields.',
    keywords: ['compress pdf', '500 kb', '500kb', '200 kb', '2 mb', 'shrink pdf', 'smaller pdf', 'upload limit', 'target size', 'reduce pdf size'],
    link: '/guides/pdfs#compress-a-pdf-to-500-kb'
  },
  {
    id: 'edit-pdf',
    name: 'Edit PDF text & pages',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'pdf',
    path: 'Open PDF → Edit',
    summary: 'Rewrite paragraphs in place while keeping unchanged lines and embedded fonts, add text or images, and comment.',
    inputsOutputs: 'PDF → edited PDF copy',
    offlineNote: '100% offline',
    limitation: 'Vertical text cannot be edited; tables are edited one cell at a time.',
    keywords: ['edit pdf', 'rewrite paragraph', 'change pdf text', 'add text', 'highlight', 'comment', 'annotate', 'pdf editor'],
    link: '/guides/pdfs#edit-a-pdf'
  },
  {
    id: 'redact-pdf',
    name: 'Redact PDF permanently',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'shield',
    path: 'Open PDF → Redact / All tools → Find and redact',
    summary: 'Permanently remove sensitive words or areas by rebuilding marked pages as images and verifying text is gone.',
    inputsOutputs: 'PDF → permanently redacted PDF copy',
    offlineNote: '100% offline',
    limitation: 'Redacted pages become images (you can run text recognition again afterwards).',
    keywords: ['redact', 'redact pdf', 'redaction', 'find and redact', 'black out', 'remove sensitive text', 'censor pdf', 'clean before sharing'],
    link: '/guides/pdfs#redact-a-pdf'
  },
  {
    id: 'fill-sign-pdf',
    name: 'Fill & sign PDF forms',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'sign',
    path: 'Open PDF → Fill & Sign',
    summary: 'Fill AcroForm fields, place a visual signature or sign with a .p12/.pfx certificate, and batch-fill forms from CSV.',
    inputsOutputs: 'PDF (+ optional CSV) → signed PDF copy',
    offlineNote: '100% offline',
    limitation: 'Older XFA forms cannot be filled. Digital signing uses certificate files rather than system keychains.',
    keywords: ['fill form', 'sign pdf', 'signature', 'fill and sign', 'certificate', 'p12', 'pfx', 'build form', 'fill many copies', 'password', 'protect pdf'],
    link: '/guides/pdfs#fill-and-sign-a-pdf'
  },
  {
    id: 'merge-split-pdf',
    name: 'Merge, split & organise PDFs',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'layers',
    path: 'All tools → Merge / Split / Organise pages',
    summary: 'Combine multiple PDFs, split or extract pages, reorder, rotate, crop, add page numbers or watermarks and repair PDFs.',
    inputsOutputs: 'One or more PDFs → new PDF copy',
    offlineNote: '100% offline',
    limitation: 'Digital signatures on originals do not authenticate a newly combined file.',
    keywords: ['merge', 'merge pdf', 'combine pdf', 'split pdf', 'extract pages', 'rotate pages', 'crop pages', 'reorder pages', 'organise pages', 'watermark', 'page numbers', 'flatten', 'repair pdf'],
    link: '/guides/pdfs#merge-pdfs'
  },
  {
    id: 'pdf-to-excel-office',
    name: 'PDF to Excel, Word & PowerPoint',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'table',
    path: 'All tools → Choose tables in a PDF / PDF to Excel / PDF to Word',
    summary: 'Extract tables and bank statements to Excel or CSV, convert PDFs to Word or PowerPoint, and convert Office files to PDF or PDF/A-2b.',
    inputsOutputs: 'PDF ↔ XLSX, CSV, DOCX, PPTX, HTML, PDF/A-2b',
    offlineNote: 'Built in (LibreOffice optional for older .doc/.xls/.ppt)',
    limitation: 'Layouts are approximate; always check the To check sheet for uncertain table cells.',
    keywords: ['pdf to excel', 'pdf to word', 'pdf to csv', 'pdf to powerpoint', 'choose tables', 'bank statement', 'office to pdf', 'word to pdf', 'excel to pdf', 'pdfa', 'pdf/a'],
    link: '/guides/pdfs#convert-a-pdf-table-to-excel'
  },
  {
    id: 'check-compare-pdf',
    name: 'Check & compare documents',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'search',
    path: 'All tools → Check document / Compare documents / Clean before sharing',
    summary: 'Inspect PDFs for hidden text, signatures and scans, strip metadata before sharing, or compare two document versions.',
    inputsOutputs: 'PDF, DOCX or image → inspection report or clean copy',
    offlineNote: '100% offline',
    limitation: 'Signature revocation checks never go online; missing revocation evidence stays unknown.',
    keywords: ['check document', 'compare documents', 'hidden text', 'sanitise', 'metadata', 'clean before sharing'],
    link: '/guides/pdfs#check-and-protect'
  },
  {
    id: 'print-pdf',
    name: 'Print & booklet presets',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'layers',
    path: 'Open PDF → Print',
    summary: 'Print documents with booklet, poster or manual two-sided presets, optional hidden form values and multi-file queues.',
    inputsOutputs: 'PDF → local printer queue',
    offlineNote: '100% offline',
    limitation: 'Windows and system dialogs print pages as pictures; physical printer testing is still limited.',
    keywords: ['print', 'printer', 'booklet', 'poster', 'two-sided', 'duplex', 'print pdf'],
    link: '/guides/pdfs#print-documents'
  },
  {
    id: 'translate-ask-pdf',
    name: 'Translate, Key sentences & Ask a document',
    category: 'pdf',
    status: 'optional',
    platforms: ALL_OS,
    icon: 'book',
    path: 'All tools → Translate / Ask a document / Key sentences',
    summary: 'Quote matching document passages with page numbers without any model, or translate locally after adding optional offline language models.',
    inputsOutputs: 'PDF, Markdown or text → quoted passages or translated copy',
    offlineNote: 'Ask/Key sentences built in; translation needs optional offline models',
    limitation: 'Translations are for understanding text, not contracts or medical advice.',
    keywords: ['translate', 'translation', 'key sentences', 'ask a document', 'language models', 'offline models'],
    link: '/models'
  },

  // --- Pictures & scans ---
  {
    id: 'ocr-scans',
    name: 'Recognise text (OCR) in scans',
    category: 'images',
    status: 'released',
    platforms: ALL_OS,
    icon: 'scan',
    path: 'All tools → Recognise text / Check recognised text',
    summary: 'Make scanned PDFs and photographed pages searchable with 60 bundled languages and review uncertain words.',
    inputsOutputs: 'Scanned PDF or images → searchable PDF, text, Word or TSV',
    offlineNote: '60 languages bundled; rarer languages added offline in Settings',
    limitation: 'Works for typed/typeset pages, not handwriting. Always check names and amounts.',
    keywords: ['ocr', 'recognise text', 'recognize text', 'searchable pdf', 'scan text', 'check recognised text', 'tesseract', 'languages'],
    link: '/guides/images-scans#make-a-scan-searchable'
  },
  {
    id: 'scan-from-device',
    name: 'Scan from a connected scanner',
    category: 'images',
    status: 'optional',
    platforms: { windows: 'unavailable', macos: 'supported', linux: 'optional' },
    icon: 'scan',
    path: 'All tools → Scan from a device',
    summary: 'Scan documents, two-sided ID cards, receipts and books straight from local scanner hardware.',
    inputsOutputs: 'Local scanner → PDF, searchable PDF, PDF/A, JPG, PNG or WebP',
    offlineNote: 'macOS built in; Linux requires SANE scanner software',
    platformNotes: {
      windows: 'Direct hardware scanning is not available on Windows yet. Scan with your scanner app or take a photo, then open the file in QuireHut.',
      linux: 'Requires SANE scanner software installed on Linux. Network scanners are not searched.'
    },
    limitation: 'Not available on Windows yet; tested with simulated scanners only.',
    keywords: ['scan', 'scanner', 'scan from a device', 'sane', 'id card scan', 'receipt scan', 'book scan', 'feeder'],
    link: '/guides/images-scans#scan-from-a-device'
  },
  {
    id: 'resize-image',
    name: 'Resize image & ID photo presets',
    category: 'images',
    status: 'released',
    platforms: ALL_OS,
    icon: 'image',
    path: 'All tools → Resize image',
    summary: 'Resize photos to exact pixels, cm or inches, or pick ready-made presets such as 600 × 600 px JPG under 200 KB.',
    inputsOutputs: 'JPG, PNG, WebP, AVIF, TIFF, GIF, BMP → resized copy',
    offlineNote: '100% offline',
    limitation: 'Camera RAW is unsupported; HEIC reading on macOS and Windows depends on system support.',
    keywords: ['resize', 'resize image', 'id photo', 'passport photo', '600x600', '600 x 600', '200 kb', '200kb', 'banner', 'crop', 'rotate', 'flip'],
    link: '/guides/images-scans#resize-an-image'
  },
  {
    id: 'compress-convert-image',
    name: 'Compress, convert & clean photos',
    category: 'images',
    status: 'released',
    platforms: ALL_OS,
    icon: 'image',
    path: 'All tools → Compress image / Convert / Remove photo details',
    summary: 'Shrink pictures to an exact size limit with side-by-side difference previews, convert formats, straighten phone photos and strip GPS metadata.',
    inputsOutputs: 'JPG, PNG, WebP, AVIF, TIFF, GIF, BMP, ICO, SVG → converted copy',
    offlineNote: '100% offline',
    limitation: 'SVG and PSD are read-only (PSD composite preview only); HEIC cannot be written.',
    keywords: ['compress image', 'shrink photo', 'convert image', 'jpg', 'png', 'webp', 'avif', 'heic', 'straighten', 'phone photo', 'exif', 'gps', 'remove photo details', 'contact sheet', 'annotate image', 'blur'],
    link: '/guides/images-scans#compress-and-clean-photos'
  },
  {
    id: 'remove-background-enlarge',
    name: 'Remove background & enlarge pictures',
    category: 'images',
    status: 'optional',
    platforms: ALL_OS,
    icon: 'image',
    path: 'All tools → Remove background / Enlarge and restore',
    summary: 'Cut out subjects locally with the built-in background model and touch-up brush, or enlarge photos with an optional local model.',
    inputsOutputs: 'Image → transparent PNG/WebP or enlarged copy',
    offlineNote: 'Background model bundled; enlarging requires optional offline model',
    limitation: 'Enlarging invents fine detail (not for ID photos or evidence) and runs slowly without a GPU.',
    keywords: ['remove background', 'cutout', 'transparent background', 'enlarge', 'upscale', 'restore photo'],
    link: '/guides/images-scans#remove-background-and-enlarge'
  },

  // --- Data & spreadsheets ---
  {
    id: 'data-studio-compare',
    name: 'Data Studio: compare spreadsheets',
    category: 'data',
    status: 'released',
    platforms: ALL_OS,
    icon: 'table',
    path: 'Home → Data Studio (renamed Spreadsheet Studio in upcoming 1.3.0)',
    summary: 'Match two spreadsheets by a key such as order number, inspect missing or changed rows and save Excel or CSV exception reports.',
    inputsOutputs: 'CSV, TSV, XLSX, JSON, XML, HTML, Markdown → Excel report or CSV exceptions',
    offlineNote: '100% offline',
    limitation: 'In v1.1.0, Data Studio compares, filters, cleans and joins tables. Full cell, formula and chart editing arrives in upcoming 1.3.0.',
    keywords: ['data studio', 'spreadsheet studio', 'compare spreadsheets', 'reconcile', 'orders', 'payments', 'csv', 'excel', 'xlsx', 'tsv', 'diff tables', 'clean table', 'join tables'],
    link: '/guides/spreadsheets#compare-spreadsheets-offline'
  },

  // --- Markdown ---
  {
    id: 'markdown-studio',
    name: 'Markdown Studio & PDF publishing',
    category: 'markdown',
    status: 'released',
    platforms: ALL_OS,
    icon: 'text',
    path: 'Home → Markdown Studio / All tools → Markdown to PDF',
    summary: 'Write Markdown beside a live preview with tables, formulas and Mermaid diagrams, then publish to tagged PDF, Word, HTML or page images.',
    inputsOutputs: '.md, .markdown, .mdown → PDF, DOCX, HTML, PNG/JPG or SVG drawings',
    offlineNote: '100% offline (remote images are never fetched)',
    limitation: 'Only local pictures and data files you explicitly allow are included in exports.',
    keywords: ['markdown', 'markdown studio', 'markdown to pdf', 'md to pdf', 'mermaid', 'diagrams', 'charts', 'report', 'table of contents'],
    link: '/guides/markdown#markdown-studio'
  },

  // --- Video, audio & capture ---
  {
    id: 'screen-capture-mic',
    name: 'Screenshots & screen recording (microphone)',
    category: 'media',
    status: 'released',
    platforms: { windows: 'supported', macos: 'supported', linux: 'optional' },
    icon: 'record',
    path: 'All tools → Capture and record',
    summary: 'Take area, window, display or guided scrolling screenshots, inspect colours and pixels, and record your screen with microphone audio.',
    inputsOutputs: 'Screen / microphone → PNG, JPG, WebP or video recording',
    offlineNote: '100% offline; Linux recording needs GStreamer “bad” & “libav” plug-ins',
    platformNotes: {
      linux: 'Requires GStreamer “bad” and “libav” plug-ins plus desktop screen sharing. Run Repair video or audio before editing a Linux recording.',
      macos: 'Grant Screen & System Audio Recording and Microphone in System Settings → Privacy & Security.'
    },
    limitation: 'Recording computer sound and region-only video capture are not available on macOS or Linux.',
    keywords: ['screenshot', 'screen capture', 'capture and record', 'screen recorder', 'record screen', 'record microphone', 'scrolling screenshot', 'eyedropper', 'measure pixels'],
    link: '/guides/media-capture#capture-screenshots-and-record-your-screen'
  },
  {
    id: 'record-computer-audio',
    name: 'Record computer sound & screen region',
    category: 'media',
    status: 'optional',
    platforms: { windows: 'experimental', macos: 'unavailable', linux: 'unavailable' },
    icon: 'record',
    path: 'All tools → Capture and record (Windows only)',
    summary: 'Record system playback audio or draw a specific screen region to record on Windows.',
    inputsOutputs: 'Windows screen / system audio → video recording',
    offlineNote: 'Windows only; untested on real Windows hardware',
    platformNotes: {
      macos: 'Recording computer sound or only part of the screen is not available on macOS. You can record your screen with microphone audio on macOS.',
      linux: 'Recording computer sound or only part of the screen is not available on Linux. You can record your screen with microphone audio after installing GStreamer bad and libav plug-ins.',
      windows: 'Available in Windows builds, but has not been verified on a physical Windows computer yet. Make a short test recording first.'
    },
    limitation: 'Not available on macOS or Linux; untested on a real Windows computer.',
    keywords: ['record sound', 'computer sound', 'computer audio', 'system audio', 'desktop audio', 'record region', 'record only an area'],
    link: '/guides/media-capture#platform-recording-differences'
  },
  {
    id: 'video-audio-tools',
    name: 'Convert, cut & join video and audio',
    category: 'media',
    status: 'released',
    platforms: ALL_OS,
    icon: 'media',
    path: 'All tools → Video Tools / Audio Tools',
    summary: 'Convert, compress, cut, split and join videos or songs, extract MP3/WAV/FLAC audio, manage subtitles, replace a green screen and repair clips.',
    inputsOutputs: 'MP4, MOV, MKV, WebM, AVI, GIF, MP3, WAV, FLAC, AAC, OGG, Opus',
    offlineNote: '100% offline (built-in FFmpeg)',
    limitation: 'HEVC phone videos can be copied with Original or have audio extracted, but cannot be converted or trimmed yet.',
    keywords: ['video', 'audio', 'convert video', 'compress video', 'cut video', 'trim video', 'split video', 'join video', 'extract audio', 'mp4', 'mp3', 'webm', 'wav', 'subtitles', 'watermark video', 'green screen', 'repair video'],
    link: '/guides/media-capture#convert-video-or-extract-audio'
  },

  // --- Computer Care ---
  {
    id: 'computer-care-space',
    name: 'Computer Care: Space Map & duplicate finder',
    category: 'care',
    status: 'released',
    platforms: ALL_OS,
    icon: 'gauge',
    path: 'Home → Computer Care → Space',
    summary: 'Visualise disk usage and hidden storage, find exact duplicate files or similar photos and tidy your Downloads folder by kind.',
    inputsOutputs: 'Local folders → storage map, exact-copy review and reversible moves',
    offlineNote: '100% offline; personal folder access is opt-in',
    limitation: 'Similar photos are for visual comparison only and never auto-selected for removal.',
    keywords: ['computer care', 'system care', 'disk space', 'space map', 'hidden space', 'duplicates', 'exact copies', 'similar photos', 'tidy downloads', 'large files'],
    link: '/guides/computer-care#space-map-and-duplicates'
  },
  {
    id: 'computer-care-cleanup',
    name: 'Computer Care: Cleanup, Apps & Safety Net',
    category: 'care',
    status: 'released',
    platforms: ALL_OS,
    icon: 'shield',
    path: 'Home → Computer Care → Clean up / Apps / Privacy / Safety Net',
    summary: 'Review old caches, installed apps, startup items and browser caches, and undo eligible moves through Safety Net Recovery.',
    inputsOutputs: 'Caches & leftovers → Recovery on the same drive',
    offlineNote: '100% offline',
    limitation: 'Moving items to Recovery frees no space until you confirm permanent deletion on eligible cache batches.',
    keywords: ['clean caches', 'browser cache', 'uninstall app', 'startup items', 'login items', 'recovery', 'safety net', 'care check', 'device info', 'battery', 'cpu', 'background checks'],
    link: '/guides/computer-care#cleanup-apps-and-recovery'
  },

  // --- Files & batch ---
  {
    id: 'files-rename-sync',
    name: 'Bulk rename, folder sync & archives',
    category: 'files',
    status: 'released',
    platforms: ALL_OS,
    icon: 'layers',
    path: 'All tools → Files',
    summary: 'Preview bulk renames with one-click undo, compare and sync two folders safely, and pack or extract ZIP, TAR and TAR.GZ archives.',
    inputsOutputs: 'Folders, ZIP, TAR, TAR.GZ → renamed, synced or packed files',
    offlineNote: '100% offline',
    limitation: '7z archives are not supported. Deletions during sync require explicit review and confirmation.',
    keywords: ['rename', 'bulk rename', 'compare folders', 'sync folders', 'zip', 'tar', 'tar.gz', 'archive', 'offline transfer'],
    link: '/guides/files-automation#files-rename-and-sync'
  },
  {
    id: 'safe-copy-batch',
    name: 'Copy files safely, batches & recipes',
    category: 'files',
    status: 'released',
    platforms: ALL_OS,
    icon: 'layers',
    path: 'All tools → Copy files safely / Batch and recipes / Prepare for upload',
    summary: 'Copy SD cards or drives with read-back verification, test a batch on one sample file, save reusable recipes and verify upload rules.',
    inputsOutputs: 'Many files or drives → verified copies and batch results',
    offlineNote: '100% offline',
    limitation: 'Folder rules run only while QuireHut is open. Mac tags and empty folders are not copied.',
    keywords: ['copy files safely', 'sd card', 'usb', 'batch', 'recipes', 'folder rules', 'prepare for upload', 'automate', 'multiple files'],
    link: '/guides/files-automation#batch-and-safe-copy'
  },

  // --- Developer Tools (8 released in v1.1.0 + CLI) ---
  {
    id: 'json-studio',
    name: 'JSON Studio',
    category: 'dev',
    status: 'released',
    platforms: ALL_OS,
    icon: 'code',
    path: 'All tools → Developer Tools → JSON Studio',
    summary: 'Beautify, validate with JSON Schema, explore Tree/Graph/Table views, diff two versions, convert YAML/TOML/XML/CSV and generate typed models.',
    inputsOutputs: 'JSON, YAML, TOML, simple XML, CSV, JSONL → formatted data or code',
    offlineNote: '100% offline',
    limitation: 'Opens UTF-8 files up to 2 MB; simple XML only (no namespaces or mixed content).',
    keywords: ['json', 'json studio', 'format json', 'validate json', 'compare json', 'json schema', 'yaml', 'toml', 'xml', 'generate code', 'typescript', 'structured data'],
    link: '/developer-tools#json-studio'
  },
  {
    id: 'email-sandbox',
    name: 'Email Sandbox (local test mail)',
    category: 'dev',
    status: 'released',
    platforms: ALL_OS,
    icon: 'mail',
    path: 'All tools → Developer Tools → Email Sandbox',
    summary: 'Catch test emails locally on your machine, compare desktop and mobile previews, extract sign-in codes and test SMTP retries safely.',
    inputsOutputs: 'Local SMTP capture, EML / MBOX → sandbox inbox & previews',
    offlineNote: 'This computer only (never delivers real mail or opens outside links)',
    limitation: 'Plain local SMTP without TLS; HTML preview checks use a local support table.',
    keywords: ['email sandbox', 'test email', 'smtp', 'local mail', 'eml', 'mbox', 'otp', 'sign-in code', 'mailhog', 'mailpit'],
    link: '/developer-tools#email-sandbox'
  },
  {
    id: 'text-encoding',
    name: 'Text & Encoding',
    category: 'dev',
    status: 'released',
    platforms: ALL_OS,
    icon: 'text',
    path: 'All tools → Developer Tools → Text & Encoding',
    summary: 'Encode/decode Base64, URL and HTML entities, inspect Unicode, convert UTF-16/Windows-1252/ISO-8859-1 files, sort lines and chain saved pipelines.',
    inputsOutputs: 'UTF-8, UTF-16, Windows-1252, ISO-8859-1 text → transformed text',
    offlineNote: '100% offline',
    limitation: 'Text imports are limited to 2 MB; lossy encoding conversions stop with a warning.',
    keywords: ['text encoding', 'base64', 'url encode', 'html entities', 'unicode', 'utf-16', 'windows-1252', 'iso-8859-1', 'pipeline', 'sort lines', 'deduplicate'],
    link: '/developer-tools#text-encoding'
  },
  {
    id: 'logs-env-compare',
    name: 'Logs & .env Compare',
    category: 'dev',
    status: 'released',
    platforms: ALL_OS,
    icon: 'search',
    path: 'All tools → Developer Tools → Logs & .env Compare',
    summary: 'Filter large log files in sections and compare two .env or configuration files with automatic secret masking on copies and exports.',
    inputsOutputs: 'Log files, .env files → filtered masked reports',
    offlineNote: '100% offline',
    limitation: 'Secret masking covers recognised patterns; always review paths and custom fields before sharing.',
    keywords: ['logs', 'log filter', 'env', '.env', 'compare settings', 'mask secrets', 'large logs'],
    link: '/developer-tools#logs-env-compare'
  },
  {
    id: 'har-jwt-inspector',
    name: 'HAR & JWT Inspector',
    category: 'dev',
    status: 'released',
    platforms: ALL_OS,
    icon: 'shield',
    path: 'All tools → Developer Tools → HAR & JWT Inspector',
    summary: 'Inspect browser HAR traffic recordings with sensitive headers masked by default, and decode JWT headers and claims offline.',
    inputsOutputs: 'HAR files, JWT tokens → masked traffic report or decoded claims',
    offlineNote: '100% offline',
    limitation: 'Decoded JWT claims are inspected without verifying signatures against remote keys.',
    keywords: ['har', 'har inspector', 'jwt', 'jwt decoder', 'token', 'http traffic'],
    link: '/developer-tools#har-jwt-inspector'
  },
  {
    id: 'qr-barcodes',
    name: 'QR & Barcodes (with PDF labels)',
    category: 'dev',
    status: 'released',
    platforms: ALL_OS,
    icon: 'scan',
    path: 'All tools → Developer Tools → QR & Barcodes',
    summary: 'Generate QR codes, EAN-13 and Code 128 barcodes as SVG or PNG, scan saved code images and export printable PDF label sheets from CSV/JSON.',
    inputsOutputs: 'Text, CSV/JSON or PNG/JPEG → SVG, PNG or printable PDF label sheets',
    offlineNote: '100% offline',
    limitation: 'Code 128 holds up to 80 ASCII characters; batch label sheets support up to 500 records per run.',
    keywords: ['qr', 'qr code', 'barcode', 'ean-13', 'code 128', 'check image', 'labels', 'pdf labels', 'print labels'],
    link: '/developer-tools#qr-barcodes'
  },
  {
    id: 'design-web-helpers',
    name: 'Design & Web Helpers',
    category: 'dev',
    status: 'released',
    platforms: ALL_OS,
    icon: 'pen',
    path: 'All tools → Developer Tools → Design & Web Helpers',
    summary: 'Convert HEX/RGB/HSL/OKLCH colours, check WCAG contrast, build CSS gradients, convert rem/em units and preview sanitized HTML at mobile/desktop widths.',
    inputsOutputs: 'Colours, CSS, HTML snippets → sanitized previews and CSS code',
    offlineNote: '100% offline (HTML preview blocks scripts and remote resources)',
    limitation: 'External styles and remote images stay blocked inside HTML Preview.',
    keywords: ['color', 'colour', 'oklch', 'wcag contrast', 'gradient', 'css units', 'rem', 'html preview'],
    link: '/developer-tools#design-web-helpers'
  },
  {
    id: 'dev-utilities',
    name: 'Dev Utilities (Regex, UUID, Unix Time, Cron)',
    category: 'dev',
    status: 'released',
    platforms: ALL_OS,
    icon: 'terminal',
    path: 'All tools → Developer Tools → Dev Utilities',
    summary: 'Test regular expressions with replacements, generate v4/v7 UUID lists, convert Unix timestamps across time zones and preview cron schedules.',
    inputsOutputs: 'Patterns, counts, timestamps, cron expressions → text, CSV or JSON',
    offlineNote: '100% offline',
    limitation: 'Cron preview never schedules a real system job.',
    keywords: ['regex', 'regular expression', 'uuid', 'uuid v7', 'unix time', 'timestamp', 'cron', 'dev utilities'],
    link: '/developer-tools#dev-utilities'
  },
  {
    id: 'cli-automation',
    name: 'Command line (quirehut-cli)',
    category: 'dev',
    status: 'released',
    platforms: ALL_OS,
    icon: 'terminal',
    path: 'Installed beside QuireHut (in PATH after .deb install)',
    summary: 'Script PDF compression, image resizing, OCR, Markdown export, table comparisons, safe copies, recipes and temporary Email Sandbox instances.',
    inputsOutputs: 'Local files & recipes → processed files, CSV or JSON output',
    offlineNote: 'Local only',
    limitation: 'Local API project runs (quirehut-cli api) arrive in upcoming version 1.3.0.',
    keywords: ['cli', 'quirehut-cli', 'command line', 'terminal', 'script', 'headless'],
    link: '/cli'
  },

  // --- Upcoming in 1.3.0 (in development on main; NOT yet in v1.1.0 installers) ---
  {
    id: 'spreadsheet-studio-130',
    name: 'Spreadsheet Studio (full cell & chart editing)',
    category: 'data',
    status: 'upcoming',
    platforms: ALL_OS,
    icon: 'table',
    path: 'Upcoming in version 1.3.0 (not in v1.1.0 installers yet)',
    summary: 'Expands Data Studio with direct multi-sheet cell editing, Excel formulas, dropdowns, tick boxes, colour rules, charts, slicers, saved views and print layout.',
    inputsOutputs: 'CSV, TSV, XLSX, XLSM, ODS → edited Excel workbooks and exports',
    offlineNote: '100% offline (in development for 1.3.0)',
    limitation: 'Not included in the current v1.1.0 download yet. Use Data Studio in v1.1.0 for comparing and cleaning spreadsheets.',
    keywords: ['spreadsheet studio', 'edit excel', 'formulas', 'excel charts', 'slicers', 'saved views', 'workbook editing'],
    link: '/whats-new#spreadsheet-studio-expanding-data-studio'
  },
  {
    id: 'document-studio-130',
    name: 'Document Studio (Word editing)',
    category: 'pdf',
    status: 'upcoming',
    platforms: ALL_OS,
    icon: 'text',
    path: 'Upcoming in version 1.3.0 (not in v1.1.0 installers yet)',
    summary: 'Edit Word (.docx) copies with live page breaks, margin ruler, headers, footers, page numbers, mail-merge letters and PDF preview.',
    inputsOutputs: 'DOCX (+ CSV/XLSX for letters) → DOCX copy or PDF preview',
    offlineNote: '100% offline (in development for 1.3.0)',
    limitation: 'Not included in the current v1.1.0 download yet. In v1.1.0, use Word to PDF or PDF to Word.',
    keywords: ['document studio', 'word studio', 'edit docx', 'edit word', 'mail merge', 'letters from a list'],
    link: '/whats-new#document-studio'
  },
  {
    id: 'notes-reminders-130',
    name: 'Notes & Reminders',
    category: 'markdown',
    status: 'upcoming',
    platforms: ALL_OS,
    icon: 'book',
    path: 'Upcoming in version 1.3.0 (not in v1.1.0 installers yet)',
    summary: 'Keep local Markdown notes in your chosen folder with checklists, Today/Board/Calendar views, version history and desktop reminders.',
    inputsOutputs: 'Markdown folder, imports from Word/PDF/Notion/Keep/Evernote → local notes',
    offlineNote: '100% offline (in development for 1.3.0)',
    limitation: 'Not included in the current v1.1.0 download yet.',
    keywords: ['notes', 'reminders', 'notes and reminders', 'notebook', 'tasks', 'checklist', 'calendar', 'quick note'],
    link: '/whats-new#notes-reminders'
  },
  {
    id: 'api-studio-130',
    name: 'API Studio',
    category: 'dev',
    status: 'upcoming',
    platforms: ALL_OS,
    icon: 'code',
    path: 'Upcoming in version 1.3.0 (not in v1.1.0 installers yet)',
    summary: 'Build local mock servers, catch webhooks, import Postman/OpenAPI/cURL collections, run data-driven suites and opt in to external server requests.',
    inputsOutputs: 'API project JSON, Postman/Insomnia/OpenAPI/cURL/HAR → reports & spreadsheets',
    offlineNote: 'Starts local-only; external requests require explicit opt-in (1.3.0)',
    limitation: 'Not included in the current v1.1.0 download yet (v1.1.0 includes 8 Developer Tools).',
    keywords: ['api studio', 'api', 'rest client', 'postman', 'curl', 'openapi', 'mock server', 'webhook', 'graphql', 'websocket'],
    link: '/developer-tools#api-studio'
  },
  {
    id: 'browser-writing-130',
    name: 'Browser & Writing Assistant',
    category: 'files',
    status: 'upcoming',
    platforms: ALL_OS,
    icon: 'globe',
    path: 'Upcoming in version 1.3.0 (not in v1.1.0 installers yet)',
    summary: 'Separate window with script-free Reader Mode and optional local Ollama Writing Assistant. Interactive Browse is a Linux source-build preview only.',
    inputsOutputs: 'Public HTTPS articles → Reader Mode or Markdown Studio draft',
    offlineNote: 'Opt-in per navigation; Ollama runs locally on loopback (1.3.0)',
    limitation: 'Not included in the current v1.1.0 download yet. Interactive browsing is excluded from all installers.',
    keywords: ['browser', 'reader mode', 'writing assistant', 'ollama', 'rephrase', 'web browser'],
    link: '/help#browser-and-writing-assistant'
  }
]

// Explicit unsupported searches so users get honest explanations instead of false-positive matches.
export const unsupportedTopics = [
  {
    id: '7z-archives',
    title: '7z archives are not supported yet',
    keywords: ['7z', '7zip', '7-zip'],
    message: 'QuireHut does not bundle a 7z engine. Extract 7z files with another program first; QuireHut reads and creates ZIP, TAR and TAR.GZ archives.',
    link: '/limitations#not-available',
    linkLabel: 'See supported alternatives'
  },
  {
    id: 'camera-raw',
    title: 'Camera RAW photos are not supported yet',
    keywords: ['camera raw', 'raw photo', 'cr2', 'nef', 'arw', 'dng'],
    message: 'Develop RAW photos to JPG or TIFF in another program first, then resize, compress or convert them in QuireHut.',
    link: '/limitations#not-available',
    linkLabel: 'See picture limitations'
  },
  {
    id: 'handwriting-ocr',
    title: 'Handwriting OCR is not supported',
    keywords: ['handwriting', 'handwritten'],
    message: 'Local text recognition reads printed and typeset pages across 60 bundled languages, but does not recognise handwriting.',
    link: '/limitations#pictures-and-scans',
    linkLabel: 'Read OCR limits'
  },
  {
    id: 'xfa-forms',
    title: 'XFA PDF forms cannot be filled',
    keywords: ['xfa', 'xfa form'],
    message: 'QuireHut fills standard AcroForm PDF fields, but older XFA forms created with proprietary form designers cannot be filled here.',
    link: '/limitations#pdfs',
    linkLabel: 'Read PDF form limits'
  },
  {
    id: 'hevc-convert',
    title: 'HEVC phone videos cannot be converted or trimmed yet',
    keywords: ['hevc', 'h265', 'h.265'],
    message: 'You can copy HEVC videos into another container with Original or extract their audio, but transcoding and trimming HEVC are not available yet.',
    link: '/limitations#video-sound-and-recording',
    linkLabel: 'Read video limits'
  },
  {
    id: 'ai-summary',
    title: 'No generative AI document summaries',
    keywords: ['ai summary', 'auto summary', 'summarize', 'summarise', 'summary', 'llm'],
    message: 'QuireHut does not invent summaries. Instead, Ask a document and Key sentences quote exact matching passages with page numbers locally.',
    link: '/limitations#not-available',
    linkLabel: 'See how Ask a document works'
  }
]

// Verified platform compatibility matrix derived dynamically from release-assets.json.
export const platformSupport = [
  {
    id: 'windows',
    name: 'Windows',
    anchor: '#download-windows',
    os: 'Windows 10 or 11',
    cpu: '64-bit (x64)',
    packages: HAS_WINDOWS_STANDARD
      ? `Standard (.exe, ${release.assets['QuireHut-windows-x64-standard-setup.exe'].size}) or Full offline (.exe, ${release.assets['QuireHut-windows-x64-setup.exe'].size})`
      : `Full offline (.exe, ${release.assets['QuireHut-windows-x64-setup.exe']?.size || ''})`,
    extras: 'All core PDF, image, OCR (60 languages) and media engines included. LibreOffice optional for .doc/.xls/.ppt.',
    permissions: 'SmartScreen warns until code-signed (verify checksum first).',
    differences: 'Direct scanner hardware is not available yet (scan with your scanner app, then open). Computer sound & region recording are offered in code but untested on physical Windows hardware. HEIC depends on OS support.'
  },
  {
    id: 'macos',
    name: 'macOS',
    anchor: '#download-macos',
    os: 'macOS 12 or later',
    cpu: 'Apple silicon (M1+) or Intel',
    packages: `Apple silicon (.dmg, ${release.assets['QuireHut-macos-apple-silicon.dmg']?.size || ''}) or Intel (.dmg, ${release.assets['QuireHut-macos-intel.dmg']?.size || ''})`,
    extras: 'Check Apple menu → About This Mac for your chip. LibreOffice optional for older Office formats.',
    permissions: 'Gatekeeper warns until notarised (verify checksum, then Privacy & Security → Open Anyway).',
    differences: 'Native live screenshots and direct scanner support. Recording computer sound or a screen region alone is not available. HEIC depends on OS support.'
  },
  {
    id: 'linux',
    name: 'Linux',
    anchor: '#download-linux',
    os: 'Ubuntu 24.04+, Debian 13+ or recent x64 Linux',
    cpu: '64-bit (x64)',
    packages: [
      `.deb (${release.assets['QuireHut-linux-x64.deb']?.size || ''})`,
      `AppImage (${release.assets['QuireHut-linux-x64.AppImage']?.size || ''})`,
      HAS_LINUX_SETUP ? `optional setup .tar.gz (${release.assets['QuireHut-linux-x64-setup.tar.gz'].size})` : ''
    ].filter(Boolean).join(', '),
    extras: 'Optional .tar.gz needs GTK 3 & Python 3 (PyGObject). Scanners need SANE. Screen recording needs GStreamer “bad” & “libav” plug-ins.',
    permissions: 'Allow execution in AppImage Properties. Desktop portal prompts for screen sharing.',
    differences: 'Most hands-on testing so far. HEIC reading built in. Screen recordings need Repair before editing; computer sound & region-only recording are unavailable.'
  }
]
