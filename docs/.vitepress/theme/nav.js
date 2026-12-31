import { technical } from '../audience.mjs'

// One description of the site's main sections, shared by the desktop menu, small-screen menu and footer.
export const sections = [
  {
    id: 'tools',
    text: 'Features',
    link: '/tools',
    summary: 'Search individual tools across PDFs, spreadsheets, documents, notes, media and developer utilities.',
    pages: [
      'tools',
      'guides/pdfs',
      'guides/spreadsheets',
      'guides/documents',
      'guides/notes',
      'guides/images-scans',
      'guides/markdown',
      'guides/media-capture',
      'guides/computer-care',
      'guides/files-automation'
    ],
    items: [
      ['layers', 'All features', 'Search by task, file type or platform', '/tools'],
      ['pdf', 'PDFs and forms', 'Compress, redact, edit, convert and sign', '/guides/pdfs'],
      ['table', 'Spreadsheet Studio', 'Edit workbooks, formulas, charts and compare', '/guides/spreadsheets'],
      ['text', 'Document Studio', 'Edit Word copies, letters and PDF previews', '/guides/documents'],
      ['book', 'Notes & Reminders', 'Local Markdown notes, checklists and alerts', '/guides/notes'],
      ['image', 'Pictures and scans', 'Resize, crop, OCR and straighten', '/guides/images-scans'],
      ['media', 'Video, audio & capture', 'Record, cut, convert and extract sound', '/guides/media-capture'],
      ['gauge', 'Computer Care & files', 'Space map, caches, safe copy and batches', '/guides/computer-care']
    ]
  },
  {
    id: 'manual',
    text: 'Guides',
    link: '/help',
    summary: 'Detailed manual, formats, limits and troubleshooting.',
    pages: ['help', 'shortcuts', 'troubleshooting', 'formats', 'limits', 'limitations'],
    items: [
      ['book', 'User manual', 'Every tool, setting by setting', '/help'],
      ['layers', 'What’s new', 'What each version brought', '/whats-new'],
      ['keys', 'Shortcuts', 'Work faster from the keyboard', '/shortcuts'],
      ['help', 'Troubleshooting', 'Fix installer and file problems', '/troubleshooting'],
      ['layers', 'Supported formats', 'What can be read and written', '/formats'],
      ['gauge', 'File limits', 'How large your files can be', '/limits'],
      ['shield', 'What it can’t do yet', 'Check before an important task', '/limitations']
    ]
  },
  {
    id: 'privacy',
    text: 'Privacy',
    link: '/privacy',
    summary: 'What stays on your computer, what connects, and how to turn it off.',
    pages: ['privacy', 'download-safety'],
    items: [
      ['lock', 'Privacy and storage', 'What stays on your computer and what is saved', '/privacy'],
      ['disk', 'What remains on disk', 'History, recovery and exports', '/privacy#what-can-remain-on-disk'],
      ['globe', 'Network access', 'What connects, when and where to', '/privacy#network-access'],
      ['share', 'Share safely', 'Remove private details first', '/privacy#share-a-file-safely'],
      ['shield', 'Download safety', 'Verify checksums and warnings', '/download-safety']
    ]
  },
  {
    id: 'developers',
    text: 'Developers',
    link: '/developers',
    summary: 'The technical pages: Developer Tools, CLI, architecture and contributions.',
    pages: technical,
    items: [
      ['code', 'Overview', 'Developer tools and contributions', '/developers'],
      ['layers', 'Developer Tools', 'Browse the desktop utilities', '/developer-tools'],
      ['code', 'JSON Studio', 'Validate, compare and generate code', '/developer-tools#json-studio'],
      ['mail', 'Email Sandbox', 'Catch test mail on your machine', '/developer-tools#test-emails-locally'],
      ['terminal', 'Command line', 'Script files with quirehut-cli', '/cli'],
      ['layers', 'Architecture', 'Follow a file through the app', '/architecture'],
      ['shield', 'Security model', 'Safeguards and their limits', '/security'],
      ['text', 'Diagram syntax', 'What Markdown can draw', '/diagrams'],
      ['table', 'Limits in the code', 'Each limit and its source', '/limits-reference'],
      ['gauge', 'Performance', 'Measured speed and memory', '/performance']
    ]
  }
]

export const href = link => link.replace(/^(\/[^#]*)/, '$1.html')

// One card per Developer Tool in apps/desktop/src/lib/devtools/catalogue.ts order.
// Normalized destinations ensure no duplicate entries.
export const developerTools = [
  ['code', 'JSON Studio', 'Explore, compare and generate code', '#json-studio'],
  ['text', 'Text & Encoding', 'Convert text and clean up lists', '#text-encoding'],
  ['search', 'Logs & .env Compare', 'Search large logs and compare settings', '#logs-env-compare'],
  ['shield', 'HAR & JWT Inspector', 'Read requests and token claims', '#har-jwt-inspector'],
  ['mail', 'Email Sandbox', 'Capture mail and test retries', '#email-sandbox'],
  ['scan', 'QR & Barcodes', 'Create codes and print PDF labels', '#qr-barcodes'],
  ['pen', 'Design & Web Helpers', 'Preview HTML and check contrast', '#design-web-helpers'],
  ['terminal', 'Dev Utilities', 'Regex, UUIDs, Unix time and cron', '#dev-utilities'],
  ['code', 'API Studio', 'Test local servers, mocks and opt-in requests', '#api-studio']
]
