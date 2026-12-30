import { technical } from '../audience.mjs'

// One description of the site's main sections, shared by the desktop menu, small-screen menu and footer.
export const sections = [
  {
    id: 'tools',
    text: 'Features',
    link: '/tools',
    summary: 'Search individual tools by task or platform and open focused guides.',
    pages: [
      'tools',
      'guides/pdfs',
      'guides/images-scans',
      'guides/spreadsheets',
      'guides/markdown',
      'guides/media-capture',
      'guides/computer-care',
      'guides/files-automation'
    ],
    items: [
      ['layers', 'All features', 'Search by task, file type or platform', '/tools'],
      ['pdf', 'PDFs and forms', 'Compress, redact, edit, sign and merge', '/guides/pdfs'],
      ['image', 'Pictures and scans', 'Resize, crop, OCR and straighten', '/guides/images-scans'],
      ['table', 'Data Studio', 'Compare and clean spreadsheets offline', '/guides/spreadsheets'],
      ['text', 'Markdown Studio', 'Write reports and export to PDF', '/guides/markdown'],
      ['media', 'Video, audio & capture', 'Record, cut, convert and extract sound', '/guides/media-capture'],
      ['gauge', 'Computer Care', 'Space map, caches and safe recovery', '/guides/computer-care'],
      ['layers', 'Files and automation', 'Batch jobs, safe copy and recipes', '/guides/files-automation']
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
      ['layers', 'What’s new', 'Current v1.1.0 release and 1.3.0 preview', '/whats-new'],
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
    summary: 'What stays local, what can connect, and how to control it.',
    pages: ['privacy', 'download-safety'],
    items: [
      ['lock', 'Privacy and storage', 'What stays local and what is saved', '/privacy'],
      ['disk', 'What remains on disk', 'History, recovery and exports', '/privacy#what-can-remain-on-disk'],
      ['globe', 'Network access', 'The only times you connect', '/privacy#network-access'],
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
  ['code', 'API Studio', 'Upcoming in 1.3.0: test local servers and requests', '#api-studio']
]
