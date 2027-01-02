// What QuireHut can do, on which systems, and what it cannot do yet.
//
// Whether a feature can be downloaded comes only from release-assets.json, which the published website fills from the latest release.
// Give a feature that is not published yet the version it needs as `minVersion`. Its notices go away by
// themselves once that version is out. Never write in the text which version is current or still to come.
import release from '../release-assets.json' with { type: 'json' }

export const CURRENT_RELEASE = release.tag
export const CURRENT_VERSION = release.version
export const PUBLISHED_AT = release.publishedAt
export const RELEASE_NOTES = release.releaseUrl
const months = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December']
// Written out by hand, so the server and every browser make the same words.
export const longDate = date => {
  const [year, month, day] = date.split('-').map(Number)
  return `${day} ${months[month - 1]} ${year}`
}
export const RELEASE_DATE = longDate(PUBLISHED_AT)

export function compareSemver(a, b) {
  const pa = String(a || '0.0.0').replace(/^v/, '').split('.').map(n => Number(n) || 0)
  const pb = String(b || '0.0.0').replace(/^v/, '').split('.').map(n => Number(n) || 0)
  for (let i = 0; i < 3; i++) {
    if ((pa[i] || 0) !== (pb[i] || 0)) return (pa[i] || 0) - (pb[i] || 0)
  }
  return 0
}

// Something without a version has been there since before this list was kept.
export function isInRelease(minVersion, version = CURRENT_VERSION) {
  return !minVersion || compareSemver(version, minVersion) >= 0
}

export const categories = [
  { id: 'all', label: 'All features' },
  { id: 'pdf', label: 'PDF Studio' },
  { id: 'data', label: 'Spreadsheets' },
  { id: 'documents', label: 'Documents & notes' },
  { id: 'images', label: 'Pictures & scans' },
  { id: 'media', label: 'Video, audio & capture' },
  { id: 'care', label: 'Computer Care' },
  { id: 'files', label: 'Files & batch jobs' },
  { id: 'dev', label: 'Developer tools' }
]

export const platformFilters = [
  { id: 'all', label: 'All' },
  { id: 'windows', label: 'Windows' },
  { id: 'macos', label: 'macOS' },
  { id: 'linux', label: 'Linux' }
]

const ALL_OS = { windows: 'supported', macos: 'supported', linux: 'supported' }

// Group older names with the label a person will see when they open the tool.
function namedTools(...tools) {
  const aliases = tools.filter(Array.isArray).flatMap(([name, ...older]) => older.map(old => [old, name]))
  return {
    appTools: tools.map(tool => Array.isArray(tool) ? tool[0] : tool),
    legacyAliases: aliases.map(([old]) => old),
    renamed: Object.fromEntries(aliases)
  }
}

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
    path: 'PDF Studio → Export → Compress',
    appTools: ['Compress PDF'],
    summary: 'Shrink a PDF toward a custom target size such as 500 KB and compare small print at 200% zoom.',
    inputsOutputs: 'PDF → smaller PDF copy',
    offlineNote: 'On this computer',
    limitation: 'If selectable text cannot fit a tiny limit, rebuilding pages as images removes links and form fields.',
    keywords: ['compress pdf under', 'make a pdf smaller', 'compress pdf', 'make pdf smaller', 'reduce pdf', '500 kb', '500kb', '200 kb', '2 mb', 'shrink pdf', 'smaller pdf', 'upload limit', 'target size', 'reduce pdf size'],
    link: '/guides/pdfs#compress-a-pdf-to-500-kb'
  },
  {
    id: 'pdf-studio',
    name: 'PDF Studio',
    category: 'pdf',
    status: 'released',
    minVersion: '1.8.0',
    platforms: ALL_OS,
    icon: 'pdf',
    path: 'All tools → Studios → PDF Studio',
    appTools: ['PDF Studio'],
    summary: 'Open a PDF to edit it or start with a task. Compress, merge, split or convert files in the desktop app.',
    inputsOutputs: 'PDF, document or pictures → a new copy',
    offlineNote: 'On this computer',
    limitation: 'Check the result and any warnings before you save a copy.',
    keywords: ['pdf', 'pdf studio', 'pdf tools', 'all pdf actions'],
    link: '/guides/pdfs#pdf-studio'
  },
  {
    id: 'edit-pdf',
    name: 'Edit PDF text or pictures',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'pdf',
    path: 'PDF Studio → Edit → Edit text or pictures',
    ...namedTools(
      ['Edit PDF text or pictures', 'Edit PDF', 'PDF editor'],
      ['Read and search a PDF', 'Read and search', 'Open PDF', 'Find text in PDF'],
      ['Add text or pictures to PDF', 'Add text and pictures', 'Type on PDF', 'Write on PDF', 'Add my name'],
      'Highlight and comment',
      'Find and replace text',
      ['Add text watermark', 'Watermark PDF', 'Add watermark'],
      ['Add image watermark', 'Picture watermark for PDF'],
      ['Add printed page numbers', 'Page numbers'],
      ['Change page labels', 'Page labels']
    ),
    summary: 'Read and search PDFs, rewrite paragraphs in place keeping embedded fonts, add text or pictures, highlight and comment, find and replace text, or add page numbers, labels and watermarks.',
    inputsOutputs: 'PDF → edited PDF copy',
    offlineNote: 'On this computer',
    limitation: 'Vertical text cannot be edited; tables are edited one cell at a time.',
    keywords: ['add page numbers', 'edit pdf', 'read and search', 'rewrite paragraph', 'change pdf text', 'add text and pictures', 'highlight and comment', 'find and replace text', 'watermark', 'picture watermark', 'page numbers', 'page labels', 'annotate', 'pdf editor'],
    link: '/guides/pdfs#edit-a-pdf'
  },
  {
    id: 'redact-pdf',
    name: 'Redact PDF',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'shield',
    path: 'PDF Studio → Review & protect → Redact',
    ...namedTools(
      ['Redact PDF', 'Redact'],
      'Find and redact'
    ),
    summary: 'Permanently remove sensitive words or areas by rebuilding every page as a picture and checking that the text is gone.',
    inputsOutputs: 'PDF → permanently redacted PDF copy',
    offlineNote: 'On this computer',
    limitation: 'Every page of the copy becomes a picture. You can run text recognition again afterwards.',
    keywords: ['redact text', 'redact', 'redact pdf', 'redaction', 'find and redact', 'black out', 'remove sensitive text', 'censor pdf'],
    link: '/guides/pdfs#redact-a-pdf'
  },
  {
    id: 'fill-sign-pdf',
    name: 'Fill & Sign',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'sign',
    path: 'PDF Studio → Forms → Fill & Sign / Sign with a certificate',
    ...namedTools(
      ['Fill & Sign', 'Fill or build a form', 'Fill in PDF'],
      ['Create form fields', 'Build a form'],
      ['Fill forms from a spreadsheet', 'Fill many copies of a form'],
      ['Export form answers', 'Form data to a file'],
      ['Sign with a certificate', 'Digital signature']
    ),
    summary: 'Fill in form fields, build new ones, fill many copies from CSV, export form data, place a visual signature or sign with a .p12/.pfx certificate.',
    inputsOutputs: 'PDF (+ optional CSV) → signed PDF copy or form data (CSV, JSON, XFDF)',
    offlineNote: 'On this computer',
    limitation: 'Older XFA forms cannot be filled. Digital signing uses certificate files rather than system keychains.',
    keywords: ['add signature', 'add my signature', 'fill form', 'fill or build a form', 'build a form', 'fill many copies of a form', 'form data to a file', 'sign pdf', 'signature', 'fill and sign', 'sign with a certificate', 'certificate', 'p12', 'pfx', 'xfdf'],
    link: '/guides/pdfs#fill-and-sign-a-pdf'
  },
  {
    id: 'merge-split-pdf',
    name: 'Merge PDFs',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'layers',
    path: 'PDF Studio → Pages → Merge / Organise pages',
    ...namedTools(
      ['Merge PDFs', 'Merge', 'Combine PDFs'],
      ['Alternate front and back scans', 'Combine front and back scans'],
      ['Delete PDF pages', 'Remove pages', 'Delete page'],
      ['Rotate PDF pages', 'Rotate pages'],
      ['Crop PDF pages', 'Crop pages'],
      'Organise pages',
      ['Change PDF paper size', 'Change page size']
    ),
    summary: 'Combine PDFs and pictures, alternate scans or choose the pages to include. Reorder, delete, rotate, crop or resize pages.',
    inputsOutputs: 'PDFs or pictures → one PDF copy',
    offlineNote: 'On this computer',
    limitation: 'Digital signatures on originals do not authenticate a newly combined file.',
    keywords: ['join pdf', 'combine files', 'delete pages', 'remove a page', 'merge pdf', 'combine pdf', 'reorder pages', 'organise pages'],
    link: '/guides/pdfs#merge-pdfs'
  },
  {
    id: 'split-pdf',
    name: 'Split PDF',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'copy',
    path: 'PDF Studio → Pages → Split → One PDF / Separate files',
    ...namedTools(
      ['Split PDF', 'Split'],
      ['Save selected pages as PDF', 'Extract pages', 'Save selected pages', 'Save page', 'Save just page']
    ),
    summary: 'Save selected pages together or make separate files. Check the order, number of copies and names before saving.',
    inputsOutputs: 'PDF → one or more PDF copies',
    offlineNote: 'On this computer',
    limitation: 'Splitting keeps the original pages. Use Organise pages to delete pages from a draft.',
    keywords: ['one pdf', 'separate files', 'several files', 'split pdf', 'extract pdf pages'],
    link: '/guides/pdfs#split-pdf'
  },
  {
    id: 'pdf-to-excel',
    name: 'PDF tables and statements to Excel',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'table',
    path: 'PDF Studio → Export → Convert → Excel / Choose tables / CSV',
    appTools: ['PDF to Excel', 'Choose tables in a PDF', 'PDF to CSV'],
    summary: 'Extract structured tables and bank statements from PDFs into Excel or CSV while keeping leading zeros and flagging uncertain cells in a To check sheet.',
    inputsOutputs: 'PDF → XLSX or CSV',
    offlineNote: 'On this computer',
    limitation: 'Needs selectable text (run Recognise text first on scanned statements). Always verify totals in the To check sheet.',
    keywords: ['pdf to excel', 'pdf to csv', 'choose tables in a pdf', 'choose tables', 'bank statement', 'extract table'],
    link: '/guides/pdfs#convert-a-pdf-table-to-excel'
  },
  {
    id: 'pdf-office-convert',
    name: 'Convert PDF',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'layers',
    path: 'PDF Studio → File → Create PDF / Export → Convert',
    ...namedTools(
      'Convert PDF',
      ['Create PDF', 'Make a PDF'],
      ['Documents to PDF', 'Word to PDF'],
      ['Spreadsheet to PDF', 'Excel to PDF'],
      ['Slides to PDF', 'PowerPoint to PDF'],
      'Web page or text to PDF',
      'Images to PDF',
      'PDF to Word',
      'PDF to PowerPoint',
      'PDF to Markdown',
      'PDF to text',
      'PDF to web page',
      'PDF to JPG',
      'PDF to PNG',
      'PDF to WebP',
      ['Extract original pictures from PDF', 'Extract pictures', 'Extract images', 'Extract images from PDF'],
      ['Create archive PDF (PDF/A)', 'PDF for archiving'],
      'PDF to greyscale',
      'New PDF'
    ),
    summary: 'Convert PDFs to Word, PowerPoint, Markdown, text, HTML or page images, turn Office files, web pages, text or photos into PDF, extract embedded pictures, convert to greyscale or archive as PDF/A-2b.',
    inputsOutputs: 'DOCX, PPTX, XLSX, ODT, RTF, HTML, text, Markdown or pictures → PDF. PDF → Word, PowerPoint, HTML, text, Markdown, JPG, PNG, WebP or PDF/A-2b',
    offlineNote: 'On this computer. Older .doc, .xls, .ppt and .odp files need LibreOffice.',
    limitation: 'Word and PowerPoint copies may have a different layout.',
    keywords: ['convert to pdf', 'convert from pdf', 'pdf to word', 'word to pdf', 'documents to pdf', 'spreadsheet to pdf', 'excel to pdf', 'slides to pdf', 'powerpoint to pdf', 'office to pdf', 'web page or text to pdf', 'html to pdf', 'images to pdf', 'pdf to powerpoint', 'pdf to markdown', 'pdf to text', 'pdf to web page', 'pdf to jpg', 'pdf to png', 'pdf to webp', 'extract pictures', 'pdf for archiving', 'pdfa', 'pdf/a', 'pdf to greyscale', 'grayscale'],
    link: '/guides/pdfs#convert-pdfs-and-office'
  },
  {
    id: 'protect-pdf',
    name: 'Protect and clean a PDF',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'lock',
    path: 'PDF Studio → Review & protect → Password / Clean before sharing',
    ...namedTools(
      ['Add a PDF password', 'Protect PDF'],
      ['Remove a PDF password', 'Remove password', 'Unlock PDF'],
      'Clean before sharing',
      ['PDF title and details', 'Title and details'],
      ['Make fields and comments permanent', 'Flatten', 'Make form read only'],
      'Repair PDF'
    ),
    summary: 'Encrypt a PDF with an open password, unlock a password-protected copy, strip metadata and hidden details, edit document title/author properties, flatten forms or repair damaged PDFs.',
    inputsOutputs: 'PDF → protected, unlocked, flattened, repaired or cleaned PDF copy',
    offlineNote: 'On this computer. Passwords are never saved or logged.',
    limitation: 'A forgotten open password cannot be recovered.',
    keywords: ['protect and review', 'protect pdf', 'password', 'encrypt pdf', 'lock pdf', 'remove password', 'unlock pdf', 'decrypt pdf', 'clean before sharing', 'sanitise', 'metadata', 'title and details', 'flatten', 'repair pdf'],
    link: '/guides/pdfs#check-and-protect'
  },
  {
    id: 'check-compare-pdf',
    name: 'Check and compare PDFs',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'search',
    path: 'PDF Studio → Review & protect → Check document / Compare PDFs / Export comments',
    ...namedTools(
      ['Check document', 'Inspect PDF', 'Check signatures'],
      ['Compare PDFs', 'Compare documents'],
      ['Export comments', 'List comments']
    ),
    summary: 'Inspect PDFs for hidden text, signatures and scans, export a list of comments, or compare two PDF versions side by side.',
    inputsOutputs: 'Two PDFs or a PDF/image → inspection, comment list or PDF diff report',
    offlineNote: 'On this computer',
    limitation: 'Use Document Studio to compare Word files. Evidence in a PDF may show that a certificate was withdrawn. If the evidence is missing or out of date, the status stays unknown.',
    keywords: ['check document', 'compare documents', 'compare pdf', 'diff pdf', 'hidden text', 'list comments', 'export comments'],
    link: '/guides/pdfs#check-and-protect'
  },
  {
    id: 'print-pdf',
    name: 'Print & booklet presets',
    category: 'pdf',
    status: 'released',
    platforms: ALL_OS,
    icon: 'layers',
    path: 'PDF Studio → File → Print',
    ...namedTools(
      'Print',
      ['Pages per sheet', 'Several pages per sheet']
    ),
    summary: 'Print documents with booklet, poster or manual two-sided presets, optional hidden form values and multi-file queues.',
    inputsOutputs: 'PDF → local printer queue',
    offlineNote: 'On this computer',
    limitation: 'Windows and system dialogs print pages as pictures; physical printer testing is still limited.',
    keywords: ['n-up', 'print', 'printer', 'booklet', 'poster', 'two-sided', 'duplex', 'print pdf'],
    link: '/guides/pdfs#print-documents'
  },
  {
    id: 'translate-ask-pdf',
    name: 'Find related passages or translate',
    category: 'pdf',
    status: 'optional',
    platforms: ALL_OS,
    icon: 'book',
    path: 'PDF Studio → Scan & read → Find related passages / Translate / Key sentences',
    ...namedTools(
      'Translate',
      ['Find related passages', 'Ask a document'],
      'Key sentences'
    ),
    summary: 'Quote matching document passages with page numbers without any model, or translate after adding optional language models from files.',
    inputsOutputs: 'PDF, Markdown or text → quoted passages or translated copy',
    offlineNote: 'On this computer. Find related passages and Key sentences are built in. Translation needs language models that you add from files.',
    limitation: 'Translations are for understanding text, not contracts or medical advice.',
    keywords: ['translate', 'translation', 'key sentences', 'ask a document', 'language models', 'offline models'],
    link: '/models'
  },

  // --- Pictures & scans ---
  {
    id: 'ocr-scans',
    name: 'Make scans searchable (OCR)',
    category: 'images',
    status: 'released',
    platforms: ALL_OS,
    icon: 'scan',
    path: 'PDF Studio → Scan & read → Recognise text / Review recognised text / Export text and positions',
    ...namedTools(
      ['Recognise text', 'Make PDF searchable'],
      ['Review recognised text', 'Check recognised text'],
      ['Export text and positions', 'Text and positions from scans']
    ),
    summary: 'Make scanned PDFs and photographed pages searchable with 60 bundled languages, review uncertain words or export recognised text with coordinates.',
    inputsOutputs: 'Scanned PDF or images → searchable PDF, text, Word or TSV with positions',
    offlineNote: 'On this computer. 60 languages are included. Rarer languages are added from files in Settings.',
    limitation: 'Works for typed/typeset pages, not handwriting. Always check names and amounts.',
    keywords: ['scan pdf', 'scan and read', 'ocr', 'recognise text', 'recognize text', 'searchable pdf', 'scan text', 'check recognised text', 'text and positions from scans', 'tesseract', 'languages'],
    link: '/guides/images-scans#make-a-scan-searchable'
  },
  {
    id: 'scan-from-device',
    name: 'Scan from a device',
    category: 'images',
    status: 'optional',
    platforms: { windows: 'unavailable', macos: 'optional', linux: 'optional' },
    icon: 'scan',
    path: 'PDF Studio → Scan & read → Scan from a device',
    appTools: ['Scan from a device'],
    summary: 'Scan documents, two-sided ID cards, receipts and books straight from local scanner hardware.',
    inputsOutputs: 'Local scanner → PDF, searchable PDF, PDF/A, JPG, PNG or WebP',
    offlineNote: 'On this computer. Needs the free SANE scanner software on macOS and Linux.',
    platformNotes: {
      windows: 'Direct hardware scanning is not available on Windows yet. Scan with your scanner app or take a photo, then open the file in QuireHut.',
      macos: 'Needs the free SANE scanner software, which you install yourself. Scanners on a network are not searched.',
      linux: 'Needs the free SANE scanner software, which you install yourself. Scanners on a network are not searched.'
    },
    limitation: 'Not available on Windows yet; elsewhere it needs the free SANE scanner software. Only tried with simulated scanners so far.',
    keywords: ['scan pdf', 'scan', 'scanner', 'scan from a device', 'scan document', 'scan a document', 'scan paper', 'sane', 'id card scan', 'receipt scan', 'book scan', 'feeder'],
    link: '/guides/images-scans#scan-from-a-device'
  },
  {
    id: 'resize-image',
    name: 'Resize pictures and ID photos',
    category: 'images',
    status: 'released',
    platforms: ALL_OS,
    icon: 'image',
    path: 'All tools → Resize image',
    appTools: ['Resize image'],
    summary: 'Resize photos to exact pixels, cm or inches, or pick ready-made presets such as 600 × 600 px JPG under 200 KB.',
    inputsOutputs: 'JPG, PNG, WebP, AVIF, TIFF, GIF, BMP → resized copy',
    offlineNote: 'On this computer',
    limitation: 'Camera RAW is unsupported; Opening HEIC photos depends on your system.',
    keywords: ['resize photo', 'resize', 'resize image', 'id photo', 'passport photo', '600x600', '600 x 600', '200 kb', '200kb', 'banner'],
    link: '/guides/images-scans#resize-an-image'
  },
  {
    id: 'image-studio',
    name: 'Image Studio',
    category: 'images',
    status: 'released',
    minVersion: '1.10.0',
    platforms: ALL_OS,
    icon: 'image',
    path: 'Home → Image Studio',
    appTools: ['Image Studio'],
    summary: 'Edit photos with layers, adjust brightness and compare the finished picture. Keep edits in a project.',
    inputsOutputs: 'Picture → picture copy or project',
    offlineNote: 'On this computer',
    limitation: 'Keep the unchanged original and any placed pictures with your project.',
    keywords: ['photo layers', 'auto enhance', 'image editor'],
    link: '/guides/images-scans#image-studio'
  },
  {
    id: 'video-studio',
    name: 'Video Studio',
    category: 'media',
    status: 'released',
    minVersion: '1.10.0',
    platforms: ALL_OS,
    icon: 'media',
    path: 'Home → Video Studio',
    appTools: ['Video Studio'],
    summary: 'Trim a recording, mark split points and position a subject in a portrait or square crop.',
    inputsOutputs: 'Video → video copy or project',
    offlineNote: 'On this computer',
    limitation: 'Choose a quality that makes a new video when you crop or cut.',
    keywords: ['video editor', 'portrait video', 'split points'],
    link: '/guides/media-capture#video-studio'
  },
  {
    id: 'audio-studio',
    name: 'Audio Studio',
    category: 'media',
    status: 'released',
    minVersion: '1.10.0',
    platforms: ALL_OS,
    icon: 'media',
    path: 'Home → Audio Studio',
    appTools: ['Audio Studio'],
    summary: 'Loop a selection, silence a range, review pauses and adjust voice levels or steady background noise.',
    inputsOutputs: 'Audio or video → audio copy or project',
    offlineNote: 'On this computer',
    limitation: 'Noise reduction can change speech. Listen to a sample before saving.',
    keywords: ['voice cleanup', 'audio editor', 'silence range'],
    link: '/guides/media-capture#audio-studio'
  },
  {
    id: 'compress-convert-image',
    name: 'Edit, compress and convert pictures',
    category: 'images',
    status: 'released',
    platforms: ALL_OS,
    icon: 'image',
    path: 'All tools → Compress image / Convert image / Picture editor',
    ...namedTools(
      'Compress image',
      ['Convert image', 'Convert'],
      'Crop image',
      'Straighten a page photo',
      'Clean up scans',
      'Rotate and flip',
      'Light and colour',
      'Text, shapes and blur',
      'Contact sheet',
      'Remove photo details'
    ),
    summary: 'Shrink pictures to a size limit with side-by-side difference previews, convert formats, crop, rotate and flip, adjust light and colour, add text/shapes/blur, straighten phone photos, clean up scans, build contact sheets and strip GPS metadata.',
    inputsOutputs: 'JPG, PNG, WebP, AVIF, TIFF, GIF, BMP, ICO, SVG → edited or converted copy',
    offlineNote: 'On this computer',
    limitation: 'SVG and PSD are read-only (PSD composite preview only); HEIC cannot be written.',
    keywords: ['blur face', 'blur a photo', 'hide a face', 'compress image', 'shrink photo', 'convert', 'convert image', 'crop image', 'rotate and flip', 'light and colour', 'brightness', 'contrast', 'text shapes and blur', 'straighten a page photo', 'clean up scans', 'contact sheet', 'remove photo details', 'jpg', 'png', 'webp', 'avif', 'heic', 'exif', 'gps', 'blur'],
    link: '/guides/images-scans#compress-and-clean-photos'
  },
  {
    id: 'remove-background-enlarge',
    name: 'Remove a background or enlarge',
    category: 'images',
    status: 'released',
    platforms: ALL_OS,
    icon: 'image',
    path: 'All tools → Remove background / Enlarge and restore',
    appTools: ['Remove background', 'Enlarge and restore'],
    summary: 'Cut out subjects locally with the built-in background model and touch-up brush, or enlarge photos.',
    inputsOutputs: 'Image → transparent PNG/WebP or enlarged copy',
    offlineNote: 'On this computer',
    limitation: 'Enlarging invents fine detail (not for ID photos or evidence) and can take several minutes.',
    keywords: ['remove background', 'cutout', 'transparent background', 'enlarge', 'enlarge and restore', 'upscale', 'restore photo'],
    link: '/guides/images-scans#remove-background-and-enlarge'
  },

  // --- Data & spreadsheets ---
  {
    id: 'spreadsheet-studio',
    name: 'Spreadsheet Studio',
    category: 'data',
    status: 'released',
    minVersion: '1.3.0',
    platforms: ALL_OS,
    icon: 'table',
    path: 'Home → Spreadsheet Studio',
    appTools: ['Spreadsheet Studio'],
    legacyAliases: ['Data Studio'],
    summary: 'Edit Excel workbooks with formulas, charts, slicers, saved views and print layout, or compare two tables to find missing and changed rows.',
    inputsOutputs: 'CSV, TSV, XLSX, XLSM, ODS, JSON, XML, HTML, Markdown → XLSX, CSV, JSON, PDF',
    offlineNote: 'On this computer',
    limitation: 'Comparing never changes either file. Macros in .xlsm files are kept but never run.',
    keywords: ['spreadsheet studio', 'data studio', 'compare spreadsheets', 'reconcile', 'orders', 'payments', 'edit excel', 'formulas', 'excel charts', 'slicers', 'saved views', 'csv', 'excel', 'xlsx', 'xlsm', 'ods', 'tsv', 'diff tables', 'clean table', 'join tables'],
    link: '/guides/spreadsheets#compare-spreadsheets-offline'
  },

  // --- Documents, notes & Markdown ---
  {
    id: 'document-studio',
    name: 'Document Studio',
    category: 'documents',
    status: 'released',
    minVersion: '1.3.0',
    platforms: ALL_OS,
    icon: 'text',
    path: 'All tools → Document Studio',
    appTools: ['Document Studio'],
    legacyAliases: ['Word Studio'],
    summary: 'Edit Word (.docx) copies in page view with a margin ruler, headers and footers, live contents lists, tracked suggestions, mail-merge letters, DOCX comparison and PDF preview.',
    inputsOutputs: 'DOCX (+ CSV/XLSX for letters) → DOCX copy, PDF, Markdown or text. PPTX, ODT, RTF, HTML and text open for reading',
    offlineNote: 'On this computer. LibreOffice is optional for older .doc/.odp files.',
    limitation: 'Complex Word objects and protected sections stay read-only. Check columns and final page breaks in PDF preview.',
    keywords: ['document studio', 'word studio', 'edit docx', 'edit word', 'word processor', 'mail merge', 'letters from a list', 'compare docx', 'page view', 'ruler'],
    link: '/guides/documents#edit-word-document'
  },
  {
    id: 'notes-reminders',
    name: 'Notes & Reminders',
    category: 'documents',
    status: 'released',
    minVersion: '1.3.0',
    platforms: ALL_OS,
    icon: 'book',
    path: 'All tools → Notes & Reminders',
    appTools: ['Notes & Reminders'],
    summary: 'Keep local Markdown notes in your chosen folder with checklists, Today/Board/Calendar views, version history, links to PDF pages or cells, and desktop reminders.',
    inputsOutputs: 'Markdown folder, Word/PDF/Excel/Evernote/Keep/Notion imports → local notes, PDF, DOCX, HTML or .ics',
    offlineNote: 'On this computer',
    limitation: 'Reminders alert while QuireHut is running; missed alerts appear when you reopen the app.',
    keywords: ['notes', 'reminders', 'notes and reminders', 'notebook', 'tasks', 'checklist', 'calendar', 'quick note', 'new note', 'evernote', 'notion', 'google keep'],
    link: '/guides/notes#local-notes'
  },
  {
    id: 'markdown-studio',
    name: 'Markdown Studio',
    category: 'documents',
    status: 'released',
    platforms: ALL_OS,
    icon: 'text',
    path: 'Home → Markdown Studio / All tools → Markdown to PDF',
    appTools: ['Markdown Studio', 'Markdown to PDF'],
    summary: 'Write Markdown beside a live preview with tables, formulas and Mermaid diagrams, then publish to tagged PDF, Word, HTML or page images.',
    inputsOutputs: '.md, .markdown, .mdown → PDF, DOCX, HTML, PNG/JPG or SVG drawings',
    offlineNote: 'On this computer. Remote images are never fetched.',
    limitation: 'Only local pictures and data files you explicitly allow are included in exports.',
    keywords: ['markdown', 'markdown studio', 'markdown to pdf', 'md to pdf', 'mermaid', 'diagrams', 'charts', 'report', 'table of contents'],
    link: '/guides/markdown#markdown-studio'
  },

  // --- Video, audio & capture ---
  {
    id: 'screen-capture-mic',
    name: 'Screenshots and screen recording',
    category: 'media',
    status: 'released',
    platforms: { windows: 'supported', macos: 'supported', linux: 'optional' },
    icon: 'record',
    path: 'All tools → Capture and record',
    appTools: ['Capture and record'],
    summary: 'Take area, window, display or guided scrolling screenshots, inspect colours and pixels, and record your screen with microphone audio.',
    inputsOutputs: 'Screen / microphone → PNG, JPG, WebP or video recording',
    offlineNote: 'On this computer. Linux recording needs GStreamer “bad” & “libav” plug-ins.',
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
    name: 'Record computer sound or a region',
    category: 'media',
    status: 'optional',
    platforms: { windows: 'experimental', macos: 'unavailable', linux: 'unavailable' },
    icon: 'record',
    path: 'All tools → Capture and record (Windows only)',
    appTools: [],
    summary: 'Record system playback audio or draw a specific screen region to record on Windows.',
    inputsOutputs: 'Windows screen / system audio → video recording',
    offlineNote: 'On this computer. Windows only; untested on real Windows hardware.',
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
    name: 'Cut, convert and join video or sound',
    category: 'media',
    status: 'released',
    platforms: ALL_OS,
    icon: 'media',
    path: 'All tools → Video Tools / Audio Tools',
    appTools: [
      'Convert and compress video',
      'Convert and extract audio',
      'Split video',
      'Split audio',
      'Join videos',
      'Join audio',
      'Watermark video',
      'Add sound to a video',
      'Pictures from a video',
      'Subtitles',
      'Replace a green screen',
      'Repair video or audio'
    ],
    summary: 'Convert, compress, cut, split and join videos or songs, extract MP3/WAV/FLAC audio, add sound, save stills, manage subtitles, watermark, replace a green screen and repair clips.',
    inputsOutputs: 'MP4, MOV, MKV, WebM, AVI, GIF, MP3, WAV, FLAC, AAC, OGG, Opus',
    offlineNote: 'On this computer',
    limitation: 'HEVC phone videos can be copied with Original or have audio extracted, but cannot be converted or trimmed yet.',
    keywords: ['crop video', 'm4a', 'mp3', 'cut video', 'video', 'audio', 'convert and compress video', 'convert and extract audio', 'convert video', 'compress video', 'cut video', 'trim video', 'split video', 'split audio', 'join videos', 'join audio', 'extract audio', 'add sound to a video', 'pictures from a video', 'mp4', 'mp3', 'webm', 'wav', 'subtitles', 'watermark video', 'replace a green screen', 'green screen', 'repair video or audio'],
    link: '/guides/media-capture#convert-video-or-extract-audio'
  },

  // --- Computer Care ---
  {
    id: 'computer-care-space',
    name: 'Computer Care: space and copies',
    category: 'care',
    status: 'released',
    platforms: ALL_OS,
    icon: 'gauge',
    path: 'All tools → Computer Care → Space',
    appTools: ['Computer Care'],
    summary: 'Map hidden storage, review matching caches and package downloads, find exact copies or similar photos and tidy Downloads.',
    inputsOutputs: 'Local folders → storage map, exact-copy review and reversible moves',
    offlineNote: 'On this computer. Personal folder access is opt-in.',
    limitation: 'Similar photos are for visual comparison only and never auto-selected for removal.',
    keywords: ['free up disk space', 'free up space', 'disk full', 'computer care', 'system care', 'disk space', 'space map', 'hidden space', 'duplicates', 'exact copies', 'similar photos', 'tidy downloads', 'large files'],
    link: '/guides/computer-care#space-map-and-duplicates'
  },
  {
    id: 'computer-care-cleanup',
    name: 'Computer Care: cleanup and recovery',
    category: 'care',
    status: 'released',
    platforms: ALL_OS,
    icon: 'shield',
    path: 'All tools → Computer Care → Clean up / Apps / Privacy / Recovery',
    appTools: [],
    summary: 'Review old caches, installed apps and startup items. Recheck incomplete groups and see how much free space changed.',
    inputsOutputs: 'Reviewed files → Recovery on the same drive or system Trash',
    offlineNote: 'On this computer',
    limitation: 'Recovery holds files for undo and still uses space. Permanently deleting eligible caches is a separate decision.',
    keywords: ['clean caches', 'browser cache', 'uninstall app', 'startup items', 'login items', 'recovery', 'safety net', 'care check', 'device info', 'battery', 'cpu', 'background checks'],
    link: '/guides/computer-care#cleanup-apps-and-recovery'
  },

  // --- Files & batch ---
  {
    id: 'files-rename-sync',
    name: 'Rename, sync and pack files',
    category: 'files',
    status: 'released',
    platforms: ALL_OS,
    icon: 'layers',
    path: 'All tools → Files',
    appTools: ['Files'],
    summary: 'Preview bulk renames with one-click undo, compare and sync two folders safely, and pack or extract ZIP, TAR and TAR.GZ archives.',
    inputsOutputs: 'Folders, ZIP, TAR, TAR.GZ → renamed, synced or packed files',
    offlineNote: 'On this computer',
    limitation: '7z archives are not supported. Deletions during sync require explicit review and confirmation.',
    keywords: ['files', 'rename', 'bulk rename', 'compare folders', 'sync folders', 'zip', 'tar', 'tar.gz', 'archive', 'offline transfer'],
    link: '/guides/files-automation#files-rename-and-sync'
  },
  {
    id: 'safe-copy-batch',
    name: 'Safe copies, batches and recipes',
    category: 'files',
    status: 'released',
    platforms: ALL_OS,
    icon: 'layers',
    path: 'All tools → Copy files safely / Batch and recipes / Prepare for upload',
    appTools: ['Copy files safely', 'Batch and recipes', 'Prepare for upload'],
    summary: 'Copy SD cards or drives with read-back verification, test a batch on one sample file, save reusable recipes and verify upload rules.',
    inputsOutputs: 'Many files or drives → verified copies and batch results',
    offlineNote: 'On this computer',
    limitation: 'Folder rules run only while QuireHut is open. Mac tags and empty folders are not copied.',
    keywords: ['copy files safely', 'sd card', 'usb', 'batch', 'batch and recipes', 'recipes', 'folder rules', 'prepare for upload', 'automate', 'multiple files'],
    link: '/guides/files-automation#batch-and-safe-copy'
  },

  // --- Developer Tools and the command line ---
  {
    id: 'json-studio',
    name: 'JSON Studio',
    category: 'dev',
    status: 'released',
    platforms: ALL_OS,
    icon: 'code',
    path: 'All tools → Developer Tools → JSON Studio',
    appTools: ['Developer Tools', 'JSON Studio'],
    summary: 'Beautify, validate with JSON Schema, explore Tree/Graph/Table views, diff two versions, convert YAML/TOML/XML/CSV and generate typed models.',
    inputsOutputs: 'JSON, YAML, TOML, simple XML, CSV, JSONL → formatted data or code',
    offlineNote: 'On this computer',
    limitation: 'Opens UTF-8 files up to 2 MB; simple XML only (no namespaces or mixed content).',
    keywords: ['developer tools', 'json', 'json studio', 'format json', 'validate json', 'compare json', 'json schema', 'yaml', 'toml', 'xml', 'generate code', 'typescript', 'structured data'],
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
    appTools: ['Email Sandbox'],
    summary: 'Catch test emails locally on your machine, compare desktop and mobile previews, extract sign-in codes and test SMTP retries safely.',
    inputsOutputs: 'Local SMTP capture, EML / MBOX → sandbox inbox & previews',
    offlineNote: 'On this computer. It listens on this computer only, and never delivers real mail or opens outside links.',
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
    appTools: ['Text & Encoding'],
    summary: 'Encode/decode Base64, URL and HTML entities, inspect Unicode, convert UTF-16/Windows-1252/ISO-8859-1 files, sort lines and chain saved pipelines.',
    inputsOutputs: 'UTF-8, UTF-16, Windows-1252, ISO-8859-1 text → transformed text',
    offlineNote: 'On this computer',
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
    appTools: ['Logs & .env Compare'],
    summary: 'Filter large log files in sections and compare two .env or configuration files with automatic secret masking on copies and exports.',
    inputsOutputs: 'Log files, .env files → filtered masked reports',
    offlineNote: 'On this computer',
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
    appTools: ['HAR & JWT Inspector'],
    summary: 'Inspect browser HAR traffic recordings with sensitive headers masked by default, and decode JWT headers and claims without sending them anywhere.',
    inputsOutputs: 'HAR files, JWT tokens → masked traffic report or decoded claims',
    offlineNote: 'On this computer',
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
    appTools: ['QR & Barcodes'],
    summary: 'Generate QR codes, EAN-13 and Code 128 barcodes as SVG or PNG, scan saved code images and export printable PDF label sheets from CSV/JSON.',
    inputsOutputs: 'Text, CSV/JSON or PNG/JPEG → SVG, PNG or printable PDF label sheets',
    offlineNote: 'On this computer',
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
    appTools: ['Design & Web Helpers'],
    summary: 'Convert HEX/RGB/HSL/OKLCH colours, check WCAG contrast, build CSS gradients, convert rem/em units and preview sanitized HTML at mobile/desktop widths.',
    inputsOutputs: 'Colours, CSS, HTML snippets → sanitized previews and CSS code',
    offlineNote: 'On this computer. The HTML preview blocks scripts and remote resources.',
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
    appTools: ['Dev Utilities'],
    summary: 'Test regular expressions with replacements, generate v4/v7 UUID lists, convert Unix timestamps across time zones and preview cron schedules.',
    inputsOutputs: 'Patterns, counts, timestamps, cron expressions → text, CSV or JSON',
    offlineNote: 'On this computer',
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
    appTools: [],
    summary: 'Script PDF compression, image resizing, OCR, Markdown export, table comparisons, safe copies, recipes and temporary Email Sandbox instances.',
    inputsOutputs: 'Local files & recipes → processed files, CSV or JSON output',
    offlineNote: 'On this computer',
    limitation: 'API project runs only reach servers on this computer.',
    keywords: ['cli', 'quirehut-cli', 'command line', 'terminal', 'script', 'headless'],
    link: '/cli'
  },

  {
    id: 'api-studio',
    name: 'API Studio',
    category: 'dev',
    status: 'released',
    minVersion: '1.3.0',
    platforms: ALL_OS,
    icon: 'code',
    path: 'All tools → Developer Tools → API Studio',
    ...namedTools(
      'API Studio'
    ),
    summary: 'Test local servers, run mock servers and webhook inboxes, import Postman/Insomnia/OpenAPI/cURL/HAR collections, run data-driven suites and opt in to external server requests.',
    inputsOutputs: 'API project JSON, Postman/Insomnia/OpenAPI/cURL/HAR → responses, JUnit XML & spreadsheets',
    offlineNote: 'Connects when you ask. It shows the destination and asks before each request. Requests to other servers stay off until you allow them for a project.',
    limitation: 'Remote requests stay off by default and verify HTTPS certificates; imported scripts never run.',
    keywords: ['api studio', 'api', 'rest client', 'request editor', 'postman', 'insomnia', 'curl', 'openapi', 'mock server', 'webhook', 'graphql', 'websocket'],
    link: '/developer-tools#api-studio'
  },
  {
    id: 'browser-writing',
    name: 'Browser and Writing Assistant',
    category: 'files',
    status: 'optional',
    minVersion: '1.3.0',
    platforms: ALL_OS,
    icon: 'globe',
    path: 'Settings → Manage Features',
    appTools: ['Browser'],
    summary: 'Rewrite selected text in Markdown Studio with rules on this computer, or open websites in Browser, a Preview for Linux and macOS 14 or later.',
    inputsOutputs: 'Selected text → suggested edits',
    offlineNote: 'Writing Assistant works on this computer. Browser connects when you ask. It starts off; turn it on in Settings → Manage Features.',
    limitation: 'On Windows and older Macs, websites open in your default browser. No video calls, passkeys on a Mac or films with copy protection.',
    keywords: ['browser', 'website', 'private browsing', 'writing assistant', 'ollama', 'rephrase', 'web browser'],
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
    keywords: ['camera raw', 'raw photo', 'raw photos', 'cr2', 'nef', 'arw', 'dng'],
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
    message: 'QuireHut fills in ordinary PDF forms. Older XFA forms, made with some form designers, cannot be filled in here.',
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
    keywords: ['ai summary', 'auto summary', 'document summary', 'summarize', 'summarise', 'llm'],
    message: 'QuireHut does not invent summaries. Find related passages and Key sentences quote exact matching passages with page numbers locally.',
    link: '/limitations#not-available',
    linkLabel: 'See how Find related passages works'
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
    packages: `One installer (.exe, ${release.assets['QuireHut-windows-x64-setup.exe']?.size || ''})`,
    extras: 'Nothing else for PDFs, pictures, text recognition and video. LibreOffice is only needed for old .doc, .xls and .ppt files.',
    permissions: 'Windows may say that the publisher is unknown, because the installer is not signed yet. Check the file first.',
    differences: 'Scan with the program of your scanner, then open the file here. Recording computer sound or a part of the screen has not been tried on a real Windows computer yet. HEIC photos open when Windows can read them.'
  },
  {
    id: 'macos',
    name: 'macOS',
    anchor: '#download-macos',
    os: 'macOS 12 or later',
    cpu: 'Apple silicon (M1+) or Intel',
    packages: `Apple silicon (.dmg, ${release.assets['QuireHut-macos-apple-silicon.dmg']?.size || ''}) or Intel (.dmg, ${release.assets['QuireHut-macos-intel.dmg']?.size || ''})`,
    extras: 'Look under Apple menu → About This Mac to see which chip you have. LibreOffice is only needed for old .doc, .xls and .ppt files.',
    permissions: 'macOS may refuse the app, because it is not signed yet. Check the file, then choose Privacy & Security → Open Anyway.',
    differences: 'Scanning needs the free SANE software. Recording computer sound or only a part of the screen is not available. HEIC photos open when macOS can read them.'
  },
  {
    id: 'linux',
    name: 'Linux',
    anchor: '#download-linux',
    os: 'Ubuntu 24.04+, Debian 13+ or recent x64 Linux',
    cpu: '64-bit (x64)',
    packages: `AppImage (${release.assets['QuireHut-linux-x64.AppImage']?.size || ''})`,
    extras: 'Scanning needs SANE. Screen recording needs the GStreamer “bad” and “libav” plug-ins.',
    permissions: 'Allow the AppImage to run under Properties. The system asks before the screen is recorded.',
    differences: 'Linux has had the most testing by hand. A screen recording needs Repair before you edit it. Recording computer sound or only a part of the screen is not available. HEIC photos open when the system can read them.'
  }
]
