import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vitepress'
import { technical } from './audience.mjs'
import { guides, metadata, repo, site } from './metadata.mjs'
import { searchAccessibility, searchBox } from './search.mjs'

const group = (text, pages) => ({
  text,
  items: pages.map(([text, path]) => ({ text, link: '/' + path }))
})

const everydayPages = [
  group('Get started', [['Download and install', 'start'], ['Download safety', 'download-safety'], ['Features', 'tools'], ['What’s new', 'whats-new']]),
  group('Module guides', [
    ['PDF Studio', 'guides/pdfs'],
    ['Spreadsheet Studio', 'guides/spreadsheets'],
    ['Document Studio', 'guides/documents'],
    ['Notes & Reminders', 'guides/notes'],
    ['Pictures, scans & OCR', 'guides/images-scans'],
    ['Markdown Studio', 'guides/markdown'],
    ['Video, audio & capture', 'guides/media-capture'],
    ['Computer Care', 'guides/computer-care'],
    ['Files & batch jobs', 'guides/files-automation']
  ]),
  group('Reference & help', [
    ['Complete user manual', 'help'], ['Shortcuts', 'shortcuts'], ['Troubleshooting', 'troubleshooting'],
    ['Supported formats', 'formats'], ['File limits', 'limits'], ['What it can’t do yet', 'limitations']
  ]),
  group('Your privacy', [['Privacy and storage', 'privacy']]),
  group('Building or managing software?', [['Go to the technical pages', 'developers']])
]
const technicalPages = [
  group('Developers and IT', [
    ['Overview', 'developers'], ['Developer Tools', 'developer-tools'], ['Command line', 'cli'],
    ['Security model', 'security']
  ]),
  group('Technical reference', [
    ['Diagram syntax', 'diagrams'], ['Text recognition tests', 'recognition'], ['Optional models', 'models'],
    ['Limits in the code', 'limits-reference'], ['Gaps and platforms', 'limitations-reference']
  ]),
  group('How it is built', [['Architecture', 'architecture'], ['Performance', 'performance'], ['Benchmarks', 'benchmarks']]),
  group('Looking for everyday help?', [['Go to the user manual', 'help']])
]

export default defineConfig({
  title: 'QuireHut',
  description: 'Guides for QuireHut, one free app for everyday files: each tool, its steps and its limits.',
  base: '/',
  router: { prefetchLinks: false },
  lang: 'en',
  vite: { plugins: [searchAccessibility], resolve: { alias: [searchBox] } },
  sitemap: { hostname: site },
  transformPageData: metadata,
  transformHead: ({ page }) => page === '404.md'
    ? [['meta', { name: 'robots', content: 'noindex' }]]
    : [],
  head: [['link', { rel: 'icon', href: '/quirehut.png' }]],
  srcExclude: ['release-notes.md', 'signing.md', 'specification-notes.md', 'open-checks.md'],
  // Render repository Markdown as text and code, including examples of template syntax.
  markdown: {
    theme: { light: 'github-light-high-contrast', dark: 'github-dark-high-contrast' },
    config(md) {
      md.options.html = false
      // Only specific reviewed site components are allowed as blocks. Keep raw HTML disabled in guides.
      const allowedBlocks = new Set(['<Downloads />', '<FeatureExplorer />', '<PageCards />', '<PlatformMatrix />', '<ReleaseSummary />'])
      const isAllowedBlock = raw => allowedBlocks.has(raw) || /^<AvailabilityNotice(?:\s+[^<>]*)?\s*\/>$/.test(raw)
      md.block.ruler.before('paragraph', 'site-components', (state, line, end, silent) => {
        const raw = state.src.slice(state.bMarks[line], state.eMarks[line]).trim()
        if (!isAllowedBlock(raw)) return false
        if (!silent) {
          state.push('html_block', '', 0).content = raw
          state.line = line + 1
        }
        return true
      })
      // Give the main sections a heading banner without changing how the guides read on GitHub.
      md.core.ruler.push('page-head', state => {
        const name = state.env.relativePath?.replace(/\.md$/, '')
        const banner = guides.includes(name)
        if (!banner && !technical.includes(name)) return
        const start = state.tokens.findIndex(token => token.type === 'heading_open' && token.tag === 'h1')
        if (start < 0) return
        let end = start + 3
        if (state.tokens[end]?.type === 'paragraph_open') end += 3
        const block = content => Object.assign(new state.Token('html_block', '', 0), { content })
        if (!banner) return void state.tokens.splice(start + 3, 0, block('<TechnicalNote />\n'))
        state.tokens.splice(end, 0, block('</div>\n<PageCards />\n'))
        state.tokens.splice(start, 0, block('<div class="q-head">\n<PageKicker />\n'))
      })
      // One card for each subject below the list of features, instead of one long column of links.
      md.core.ruler.push('guide-index', state => {
        if (state.env.relativePath !== 'tools.md') return
        const block = content => Object.assign(new state.Token('html_block', '', 0), { content })
        let open = false
        state.tokens = state.tokens.flatMap(token => {
          if (token.type !== 'heading_open' || token.tag !== 'h3') return [token]
          const before = block(open ? '</section>\n<section>\n' : '<div class="q-guide-index">\n<section>\n')
          open = true
          return [before, token]
        })
        if (open) state.tokens.push(block('</section>\n</div>\n'))
      })
      const docsDir = fileURLToPath(new URL('..', import.meta.url))
      const dimCache = new Map()
      const readImageSize = (src) => {
        if (dimCache.has(src)) return dimCache.get(src)
        let dims = [2560, 1600]
        try {
          const clean = src.slice(src.indexOf('screenshots/'))
          const buf = readFileSync(resolve(docsDir, clean))
          if (buf.length >= 24 && buf[0] === 0x89 && buf[1] === 0x50 && buf[2] === 0x4e && buf[3] === 0x47) {
            dims = [buf.readUInt32BE(16), buf.readUInt32BE(20)]
          } else if (buf.length >= 30 && buf.toString('ascii', 0, 4) === 'RIFF' && buf.toString('ascii', 8, 12) === 'WEBP') {
            const chunk = buf.toString('ascii', 12, 16)
            if (chunk === 'VP8X') {
              dims = [1 + (buf[24] | (buf[25] << 8) | (buf[26] << 16)), 1 + (buf[27] | (buf[28] << 8) | (buf[29] << 16))]
            } else if (chunk === 'VP8 ') {
              dims = [buf.readUInt16LE(26) & 0x3fff, buf.readUInt16LE(28) & 0x3fff]
            } else if (chunk === 'VP8L') {
              const bits = buf.readUInt32LE(21)
              dims = [(bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1]
            }
          } else if (buf.length >= 4 && buf[0] === 0xff && buf[1] === 0xd8) {
            let offset = 2
            while (offset + 9 < buf.length) {
              if (buf[offset] !== 0xff) break
              const marker = buf[offset + 1]
              if (marker === 0xc0 || marker === 0xc1 || marker === 0xc2) {
                dims = [buf.readUInt16BE(offset + 7), buf.readUInt16BE(offset + 5)]
                break
              }
              offset += 2 + buf.readUInt16BE(offset + 2)
            }
          }
        } catch {
          // Keep default dimensions if the image cannot be read.
        }
        dimCache.set(src, dims)
        return dims
      }
      const image = md.renderer.rules.image
      md.renderer.rules.image = (tokens, i, ...args) => {
        const token = tokens[i]
        const src = token.attrGet('src')
        if (src?.includes('screenshots/')) {
          token.attrSet('loading', 'lazy')
          token.attrSet('decoding', 'async')
          const [w, h] = readImageSize(src)
          token.attrSet('width', String(w))
          token.attrSet('height', String(h))
        }
        return image(tokens, i, ...args)
      }
      const highlight = md.options.highlight
      md.options.highlight = (code, lang, attrs) =>
        highlight(code, ['dot', 'plantuml', 'chart', 'map', 'geojson', 'topojson'].includes(lang) ? 'txt' : lang, attrs)
    }
  },
  themeConfig: {
    notFound: {
      title: 'This page is not here',
      quote: 'The address may be old or mistyped. Search the guides at the top, or start again from the home page.',
      linkText: 'Go to the home page',
      linkLabel: 'Go to the home page'
    },
    logo: { src: '/quirehut.png', width: 36, height: 36, alt: '' },
    // The main navigation is theme/NavMenu.vue.
    sidebar: {
      ...Object.fromEntries(technical.map(name => ['/' + name, technicalPages])),
      '/': everydayPages
    },
    outline: { level: [2,3], label: 'On this page' },
    // Everyday guides come first. The page receives this function as text, so it holds the names itself.
    search: {
      provider: 'local',
      options: {
        miniSearch: {
          // The text is kept to show the words around a result.
          options: { storeFields: ['title', 'titles', 'text'] },
          searchOptions: {
            fuzzy: 0.2,
            prefix: true,
            boost: { title: 4, text: 2, titles: 1 },
            boostDocument: new Function('id', `return /\\/(${technical.join('|')})\\.html/.test(id) ? 0.5 : 1`)
          }
        }
      }
    },
    socialLinks: [{ icon: 'github', link: repo }],
    editLink: { pattern: repo + '/edit/main/docs/:path', text: 'Suggest an edit on GitHub' }
  }
})
