// Look at the built website in real browsers: layout, touch targets, search and downloads.
//   npm run build && npm run test:browser          every browser of Playwright that is installed
//   npm run test:browser -- chromium /tools.html   one browser, one page
// Playwright is not a dependency of the website. The one that tests/ui uses is taken.
import assert from 'node:assert/strict'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { createRequire } from 'node:module'
import { extname, join, normalize } from 'node:path'
import { fileURLToPath } from 'node:url'

const load = () => {
  for (const from of [import.meta.url, join(process.execPath, '../../lib/node_modules/')]) {
    try {
      return createRequire(from)('playwright')
    } catch {
      // Try the next place.
    }
  }
  throw new Error('Install Playwright first: npm install --global playwright')
}
const playwright = load()
const dist = fileURLToPath(new URL('dist/', import.meta.url))
const release = JSON.parse(readFileSync(new URL('release-assets.json', import.meta.url), 'utf8'))
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.webp': 'image/webp', '.png': 'image/png', '.jpg': 'image/jpeg', '.svg': 'image/svg+xml', '.woff2': 'font/woff2' }

const server = createServer((request, response) => {
  let file = join(dist, normalize(decodeURIComponent(request.url.split('?')[0])))
  if (existsSync(file) && statSync(file).isDirectory()) file = join(file, 'index.html')
  const known = existsSync(file)
  response.writeHead(known ? 200 : 404, { 'content-type': types[extname(file)] ?? 'application/octet-stream' })
  response.end(readFileSync(known ? file : join(dist, '404.html')))
}).listen(0, '127.0.0.1')
await new Promise(done => server.once('listening', done))
const site = `http://127.0.0.1:${server.address().port}`

const wanted = process.argv.slice(2)
const onlyPages = wanted.filter(word => word.startsWith('/'))
const onlyBrowsers = wanted.filter(word => !word.startsWith('/'))
const routes = onlyPages.length ? onlyPages : readdirSync(dist, { recursive: true }).filter(name => name.endsWith('.html')).map(name => '/' + name.replaceAll('\\', '/')).sort()
// [width, height]. The last two are phones on their side.
const sizes = [[320, 640], [360, 780], [375, 667], [390, 844], [414, 896], [430, 932], [768, 1024], [1024, 768], [1280, 800], [1440, 900], [1920, 1080], [740, 360], [844, 390]]

/** Runs in the page. Says what is wrong with its layout, in words. */
function faults(phone) {
  const wrong = []
  const name = el => `${el.tagName.toLowerCase()}${el.id ? '#' + el.id : ''}${typeof el.className === 'string' && el.className ? '.' + el.className.trim().split(/\s+/)[0] : ''} “${(el.getAttribute('aria-label') || el.textContent || el.getAttribute('src') || '').trim().slice(0, 30)}”`
  const width = document.documentElement.clientWidth
  const shown = el => el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }) && el.getBoundingClientRect().width > 1
  if (document.documentElement.scrollWidth > width) wrong.push(`the page is ${document.documentElement.scrollWidth} wide`)
  for (const el of document.querySelectorAll('body *')) {
    // The link for screen readers is kept tiny until it has the focus.
    if (!shown(el) || el.closest('.VPSkipLink, .visually-hidden')) continue
    const box = el.getBoundingClientRect()
    // Tables and code may scroll inside their own frame. Nothing else may leave the page.
    if (box.right > width + 1 && box.left < width && !el.closest('table, pre, [class*=language-], .q-hero > :first-child, .VPSidebar, .VPLocalNav, svg')) wrong.push(`${name(el)} ends at ${Math.round(box.right)}`)
    // Words that are cut off without dots.
    if (el.matches('button, a, strong, h1, h2, h3, select, .qh-pill') && el.scrollWidth > el.clientWidth + 2 && el.clientWidth > 0 && getComputedStyle(el).overflowX !== 'visible' && getComputedStyle(el).textOverflow !== 'ellipsis') wrong.push(`${name(el)} is cut off`)
  }
  for (const img of document.images) {
    if (!shown(img) || !img.complete || !img.naturalWidth) continue
    const { width: w, height: h } = img.getBoundingClientRect()
    const style = getComputedStyle(img)
    if (style.objectFit !== 'fill') continue
    const inner = [w - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight) - parseFloat(style.borderLeftWidth) * 2, h - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom) - parseFloat(style.borderTopWidth) * 2]
    if (Math.abs(inner[0] / inner[1] / (img.naturalWidth / img.naturalHeight) - 1) > .03) wrong.push(`${name(img)} is stretched to ${Math.round(w)} × ${Math.round(h)}`)
  }
  const logo = document.querySelector('.VPNavBarTitle .logo')
  const box = logo?.getBoundingClientRect()
  if (!box || Math.abs(box.width - box.height) > .5 || box.width < 28) wrong.push(`the logo is ${box?.width} × ${box?.height}`)
  if (phone) {
    // Links inside a sentence may be smaller. Everything that stands alone needs room for a finger.
    for (const el of document.querySelectorAll('.VPNavBar button, .VPNavBar a, .q-tabs button, .q-actions a, .platform-jump a, .options a, .optional-link, .q-pill-btn, .q-subject, .q-feature-toggle, .q-motion, .q-explorer select, .q-explorer input, .mobile-btn, .copy-email, .q-footer-copy, .q-footer-email, .q-footer-links a, .q-footer-legal a, .q-more, .q-guide-link a, .q-screen a, .release-links a, .qh-btn, .q-matrix summary, .q-matrix-link')) {
      if (!shown(el)) continue
      const { width: w, height: h } = el.getBoundingClientRect()
      if (h < 43.5 || w < 40) wrong.push(`${name(el)} is only ${Math.round(w)} × ${Math.round(h)} to touch`)
    }
  }
  return [...new Set(wrong)]
}

const phone = size => size[0] < 768 || size[1] < 500
const problems = []
const report = (where, what) => problems.push([what, where])

/** Loads each page once and looks at it in every size. */
async function layout(browser, label, sizes, routes, options = {}) {
  const context = await browser.newContext(options)
  const page = await context.newPage()
  page.on('pageerror', error => report(`${label} ${page.url()}`, error.message))
  page.on('response', answer => answer.status() >= 400 && !page.url().endsWith('/404.html') && report(`${label} ${page.url()}`, `${answer.status()} for ${answer.url()}`))
  for (const route of routes) {
    await page.setViewportSize({ width: sizes[0][0], height: sizes[0][1] })
    await page.goto(site + route, { waitUntil: 'load' })
    await page.locator('.VPNavBarTitle .logo').waitFor()
    await page.evaluate(() => document.fonts.ready)
    for (const size of sizes) {
      await page.setViewportSize({ width: size[0], height: size[1] })
      // Two frames, so that the page has answered to its new size.
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
      for (const fault of await page.evaluate(faults, phone(size))) report(`${label} ${size.join('×')} ${route}`, fault)
    }
  }
  await context.close()
}

const steps = {
  async 'the features page shows a first result without scrolling, and its hint fits'(page) {
    await page.setViewportSize({ width: 320, height: 640 })
    await page.goto(site + '/tools.html')
    const card = page.locator('.q-feature-card').first()
    await card.waitFor()
    assert((await card.boundingBox()).y < 520, `The first result starts at ${(await card.boundingBox()).y}`)
    const [need, have] = await page.locator('#qh-feature-search').evaluate(input => {
      const pen = document.createElement('canvas').getContext('2d')
      pen.font = getComputedStyle(input).font
      return [pen.measureText(input.placeholder).width, input.clientWidth]
    })
    assert(need <= have, `The hint needs ${need} and has ${have}`)
  },
  async 'the features page starts short, and a subject shows only its own'(page) {
    await page.setViewportSize({ width: 1280, height: 800 })
    await page.goto(site + '/tools.html')
    const cards = page.locator('.q-feature-card')
    await cards.first().waitFor()
    const subjects = page.getByRole('group', { name: 'Choose a subject' }).getByRole('button')
    assert.equal(await cards.count(), await subjects.count() - 1, 'one card for each subject')
    const end = await page.locator('.q-guide-index').evaluate(el => el.getBoundingClientRect().bottom)
    assert(end < 2000, `The page ends at ${end}`)
    const chosen = subjects.filter({ hasText: 'Pictures & scans' })
    await chosen.click()
    await page.waitForURL(/cat=images/)
    assert.equal(await chosen.getAttribute('aria-pressed'), 'true')
    assert.equal(await cards.count(), Number((await chosen.locator('small').textContent()).match(/\d+/)[0]))
  },
  async 'the details of a feature open below its card from the keyboard, without leaving the page'(page) {
    await page.setViewportSize({ width: 390, height: 844 })
    await page.goto(site + '/tools.html')
    const card = page.locator('.q-feature-card').filter({ hasText: 'Compress PDF' })
    const button = card.getByRole('button', { name: 'Details of Compress PDF' })
    await button.waitFor()
    assert(!await card.getByText('Good to know').isVisible())
    await button.press('Enter')
    assert.equal(await button.getAttribute('aria-expanded'), 'true')
    assert(await card.getByText('Good to know').isVisible())
    assert(await card.getByText('Windows, macOS and Linux').isVisible())
    assert.match(page.url(), /tools\.html\?open=compress-pdf$/)
    // It is still open after a guide and the back button.
    await card.getByRole('link').click()
    await page.waitForURL(/pdfs\.html/)
    await page.goBack()
    await card.getByText('Good to know').waitFor()
    await button.click()
    assert(!await card.getByText('Good to know').isVisible())
    assert.match(page.url(), /tools\.html$/)
  },
  async 'a closed card says what was not tried or needs a set-up'(page) {
    await page.setViewportSize({ width: 1280, height: 800 })
    await page.goto(site + '/tools.html?q=computer+sound')
    await page.locator('.q-feature-card').filter({ hasText: 'Record computer sound' }).locator('.q-feature-tags').getByText('not tried on a real computer yet').waitFor()
    await page.goto(site + '/tools.html?q=scan+from+a+device')
    await page.locator('.q-feature-card').filter({ hasText: 'Scan from a device' }).locator('.q-feature-tags').getByText('optional setup').waitFor()
  },
  async 'every tab on the home page is in sight on a small phone and works from the keyboard'(page) {
    await page.setViewportSize({ width: 320, height: 640 })
    await page.goto(site + '/')
    const tabs = page.getByRole('tab')
    await tabs.first().waitFor()
    for (const box of await Promise.all((await tabs.all()).map(tab => tab.boundingBox()))) assert(box.x >= 0 && box.x + box.width <= 320)
    await tabs.first().focus()
    for (let i = 1; i < await tabs.count(); i++) {
      await page.keyboard.press('ArrowRight')
      assert.equal(await tabs.nth(i).getAttribute('aria-selected'), 'true')
      assert(await page.locator('.q-scene.on').isVisible())
    }
  },
  async 'one button in sight stops every background, on other pages and the next visit too'(page) {
    const moving = () => page.evaluate(() => document.getAnimations().filter(a => a.playState === 'running' && a.effect.getTiming().iterations === Infinity).length)
    await page.setViewportSize({ width: 1280, height: 800 })
    await page.goto(site + '/')
    const pause = page.getByRole('button', { name: 'Pause motion' })
    const play = page.getByRole('button', { name: 'Play motion' })
    await pause.waitFor()
    const { y, height } = await pause.boundingBox()
    assert(y + height < 800, `The button ends at ${y + height}`)
    assert(await moving() > 0, 'nothing moves')
    await pause.click()
    await play.waitFor()
    assert.equal(await moving(), 0, 'something still moves')
    await page.goto(site + '/start.html')
    await page.locator('html.q-still').waitFor()
    assert.equal(await moving(), 0, 'something moves on another page')
    await page.goto(site + '/')
    await play.click()
    await pause.waitFor()
    assert(await moving() > 0, 'nothing moves again')
  },
  async 'narrow windows and people who asked for less motion get a still page without the cards'(page) {
    for (const [width, height, reducedMotion] of [[390, 844, 'no-preference'], [1440, 900, 'reduce']]) {
      await page.emulateMedia({ reducedMotion })
      await page.setViewportSize({ width, height })
      await page.goto(site + '/')
      await page.locator('.q-hero h1').waitFor()
      assert.equal(await page.evaluate(() => document.getAnimations().filter(a => a.effect.getTiming().iterations === Infinity).length), 0)
      assert.equal(await page.locator('.q-sheet:visible, .q-motion:visible').count(), 0)
    }
  },
  async 'the choice of a system stands at the top of the download page'(page) {
    await page.setViewportSize({ width: 390, height: 844 })
    await page.goto(site + '/start.html')
    const choice = page.getByRole('navigation', { name: 'Choose your system' })
    await choice.waitFor()
    const { y, height } = await choice.boundingBox()
    assert(y + height < 844, `The choice ends at ${y + height}`)
    for (const [name, id] of [['Windows', 'windows'], ['macOS', 'macos'], ['Linux', 'linux']]) {
      await choice.getByRole('link', { name }).click()
      await page.waitForFunction(id => { const top = document.getElementById('download-' + id).getBoundingClientRect().top; return top > 60 && top < 300 }, id)
      assert(page.url().endsWith('#download-' + id))
    }
    for (const [file, { size }] of Object.entries(release.assets)) {
      const link = page.locator(`a[href="https://github.com/golam-sorwar/QuireHut/releases/latest/download/${file}"]`)
      assert.equal(await link.count(), 1, file)
      assert((await link.textContent()).includes(size), file)
    }
  },
  async 'the list of features keeps its search and filters after a guide and the back button'(page) {
    await page.setViewportSize({ width: 390, height: 844 })
    await page.goto(site + '/tools.html')
    await page.locator('#qh-feature-search').fill('crop image')
    await page.getByRole('button', { name: 'macOS', exact: true }).click()
    const first = page.locator('.q-feature-card').first()
    assert.match(await first.textContent(), /Tool: Crop image/)
    await first.getByRole('link').click()
    await page.waitForURL(/images-scans\.html#compress-and-clean-photos/)
    await page.goBack()
    await page.waitForURL(/tools\.html\?/)
    await page.waitForFunction(() => document.querySelector('#qh-feature-search')?.value === 'crop image')
    assert.equal(await page.getByRole('button', { name: 'macOS', exact: true }).getAttribute('aria-pressed'), 'true')
    await page.goForward()
    await page.waitForURL(/images-scans\.html#compress-and-clean-photos/)
    // The menu is a new visit: no old search, and the top of the page.
    await page.setViewportSize({ width: 1280, height: 800 })
    await page.locator('.q-nav').getByRole('link', { name: 'Features', exact: true }).click()
    await page.waitForURL(/tools\.html$/)
    await page.locator('.q-feature-card').first().waitFor()
    assert.equal(await page.locator('#qh-feature-search').inputValue(), '')
    assert.equal(await page.evaluate(() => scrollY), 0)
    // The whole list and the place in it come back.
    await page.getByRole('button', { name: /^Show all/ }).click()
    const last = page.locator('.q-feature-card').last()
    await last.scrollIntoViewIfNeeded()
    const place = await page.evaluate(() => scrollY)
    assert(place > 1500)
    await last.getByRole('link').first().click()
    await page.waitForURL(/browser|writing|files|developer|guides/)
    await page.goBack()
    await page.waitForURL(/tools\.html\?all=1/)
    await page.waitForFunction(place => Math.abs(scrollY - place) < 250, place)
  },
  async 'what is missing is said before anything else, in both searches'(page) {
    await page.setViewportSize({ width: 1280, height: 800 })
    await page.goto(site + '/tools.html')
    await page.locator('#qh-feature-search').fill('7z')
    await page.getByText('7z archives are not supported yet').waitFor()
    assert.equal(await page.locator('.q-feature-card').count(), 0)
    await page.locator('.VPNavBarSearch button').click()
    await page.getByRole('combobox', { name: 'Search the guides' }).fill('HEVC')
    await page.locator('.q-search-missing').getByText('HEVC phone videos').waitFor()
  },
  async 'search opens the exact section with the keyboard and gives the focus back'(page) {
    await page.setViewportSize({ width: 1280, height: 800 })
    await page.goto(site + '/')
    for (const [words, address] of [['Compress PDF to 500KB', /pdfs\.html#compress-a-pdf-to-500-kb$/], ['Trim video', /media-capture\.html#convert-video-or-extract-audio$/], ['API Studio', /developer-tools\.html#api-studio$/]]) {
      await page.locator('.VPNavBarSearch button').click()
      const box = page.getByRole('combobox', { name: 'Search the guides' })
      await box.fill(words)
      await page.locator('.q-search-group').first().waitFor()
      await page.waitForFunction(() => /result/.test(document.querySelector('.q-search [role=status]')?.textContent))
      await page.keyboard.press('Enter')
      await page.waitForURL(address)
    }
    await page.locator('.VPNavBarSearch button').click()
    await page.keyboard.press('Escape')
    await page.locator('.q-search').waitFor({ state: 'detached' })
    assert(await page.evaluate(() => Boolean(document.activeElement?.closest('.VPNavBarSearch'))))
  },
  async 'a picture opens large, zooms and closes with Escape'(page) {
    await page.setViewportSize({ width: 390, height: 844 })
    await page.goto(site + '/guides/pdfs.html')
    const links = page.locator('.vp-doc .q-cards a')
    assert.deepEqual(await links.locator('strong').allTextContents(), ['Compress PDF', 'Merge PDFs', 'Split PDF', 'Convert PDF'])
    await links.nth(2).press('Enter')
    await page.waitForURL(/#split-pdf$/)
    const picture = page.locator('.vp-doc p > img').first()
    await picture.scrollIntoViewIfNeeded()
    await page.locator('.vp-doc p > img[data-lightbox-ready]').first().press('Enter')
    const dialog = page.locator('dialog.qh-lightbox[open]')
    await dialog.waitFor()
    const before = (await dialog.locator('img').boundingBox()).width
    await dialog.getByRole('button', { name: 'Zoom in' }).click()
    await page.waitForFunction(width => document.querySelector('dialog.qh-lightbox img').getBoundingClientRect().width > width * 1.2, before)
    await page.keyboard.press('Escape')
    await dialog.waitFor({ state: 'detached' })
    await page.waitForFunction(() => document.activeElement?.matches('img[data-lightbox-ready]'))
  },
  async 'the menu of a phone opens and leads to a page'(page) {
    await page.setViewportSize({ width: 360, height: 780 })
    await page.goto(site + '/')
    await page.locator('.VPNavBarHamburger').click()
    await page.locator('.q-screen .q-nav-download').click()
    await page.waitForURL(/start\.html$/)
    await page.getByRole('navigation', { name: 'Choose your system' }).waitFor()
  }
}

const started = Date.now()
for (const name of ['chromium', 'firefox', 'webkit']) {
  if (onlyBrowsers.length && !onlyBrowsers.includes(name)) continue
  if (!existsSync(playwright[name].executablePath())) {
    console.log(`NOT TESTED in ${name}: it is not installed here`)
    if (onlyBrowsers.includes(name)) report(name, 'it is not installed')
    continue
  }
  const browser = await playwright[name].launch()
  // A page at 200% has half the width and twice the detail.
  const jobs = [
    ...[0, 1, 2, 3].flatMap(part => {
      const some = routes.filter((_, i) => i % 4 === part)
      return [
        () => layout(browser, name, sizes.filter(phone), some, { hasTouch: true }),
        () => layout(browser, name, sizes.filter(size => !phone(size)), some),
        () => layout(browser, name + ' dark', [[390, 844], [1280, 800]], some, { colorScheme: 'dark' })
      ]
    }),
    () => layout(browser, name + ' at 200%', [[640, 400]], routes, { deviceScaleFactor: 2 }),
    ...(onlyPages.length ? [] : Object.entries(steps).map(([title, step]) => async () => {
      const context = await browser.newContext({ hasTouch: name !== 'firefox' })
      const page = await context.newPage()
      page.setDefaultTimeout(10_000)
      try {
        await step(page)
      } catch (error) {
        report(`${name}, ${title}`, error.message.split('\n').slice(0, 3).join(' '))
      }
      await context.close()
    }))
  ]
  const queue = jobs.values()
  await Promise.all([1, 2, 3, 4].map(async () => { for (const job of queue) await job() }))
  await browser.close()
  console.log(`${name}: looked at ${routes.length} pages in ${sizes.length} sizes, in dark and at 200%${onlyPages.length ? '' : `, and took ${Object.keys(steps).length} ways through the site`}`)
}
server.close()
if (problems.length) {
  // The same fault is on many pages. Name it once, with the places.
  const places = new Map()
  for (const [what, where] of problems) places.set(what, [...places.get(what) ?? [], where])
  console.error(`${places.size} problems`)
  for (const [what, where] of places) console.error(`- ${what}\n    ${where.length} times: ${where.slice(0, 3).join(', ')}`)
  process.exit(1)
}
console.log(`No problems, ${Math.round((Date.now() - started) / 1000)} seconds`)
