// Pure, deterministic capability search and platform filtering engine.
// Tested directly by docs/.vitepress/check.mjs and used by FeatureExplorer.vue.
import { CURRENT_VERSION, capabilities, isInRelease, unsupportedTopics } from './catalog.js'

export function normalizeText(raw) {
  return String(raw ?? '')
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, ' ')
    .trim()
}

export function compactText(raw) {
  return normalizeText(raw).replace(/\s+/g, '')
}

function scoreCapability(item, qNorm, qCompact, tokens) {
  const nameNorm = normalizeText(item.name)
  const nameCompact = compactText(item.name)
  const idNorm = normalizeText(item.id)
  const toolNorms = [...(item.appTools || []), ...(item.legacyAliases || [])].map(normalizeText)
  const toolCompacts = [...(item.appTools || []), ...(item.legacyAliases || [])].map(compactText)
  const kwNorms = item.keywords.map(normalizeText)
  const kwCompacts = item.keywords.map(compactText)
  const summaryNorm = normalizeText(item.summary)
  const ioNorm = normalizeText(item.inputsOutputs)
  const pathNorm = normalizeText(item.path)

  // Exact full match on name, exact app tool name, id or keyword ranks strictly first.
  if (nameNorm === qNorm || nameCompact === qCompact || idNorm === qNorm) return 100
  if (toolNorms.includes(qNorm) || toolCompacts.includes(qCompact)) return 98
  if (kwNorms.includes(qNorm) || kwCompacts.includes(qCompact)) return 90

  // Starts-with match on name, app tool name or keyword.
  if (nameNorm.startsWith(qNorm) || toolNorms.some(t => t.startsWith(qNorm)) || kwNorms.some(k => k.startsWith(qNorm))) return 78

  // Multi-word / compact token matching across POSITIVE fields only (never limitation prose!).
  const positiveHay = [nameNorm, idNorm, ...toolNorms, ...kwNorms, summaryNorm, ioNorm, pathNorm].join(' ')
  const positiveCompact = compactText(positiveHay)
  if (qCompact.length >= 3 && positiveCompact.includes(qCompact)) {
    // Prefer whole-word boundary matches in name/appTools/keywords over substring inside another word (e.g. "print" != "printed").
    const wordRe = new RegExp(`(?:^|\\s)${qNorm.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?:$|\\s)`)
    if (wordRe.test(nameNorm) || toolNorms.some(t => wordRe.test(t)) || kwNorms.some(k => wordRe.test(k))) return 68
    if (toolCompacts.some(t => t === qCompact || t.startsWith(qCompact)) || kwCompacts.some(k => k === qCompact || k.startsWith(qCompact))) return 60
    if (wordRe.test(positiveHay)) return 45
    // Allow compact unit match like "500kb" against "500 kb" or "600x600".
    if (/\d/.test(qCompact)) return 55
  }

  // Every query token must match as a word prefix (not an accidental substring inside a different word).
  const positiveWords = positiveHay.split(' ').filter(Boolean)
  let score = 0
  for (const token of tokens) {
    const tCompact = token.replace(/\s+/g, '')
    if (
      toolNorms.some(t => t === token || t.split(' ').includes(token)) ||
      kwNorms.some(k => k === token || k.split(' ').includes(token)) ||
      nameNorm.split(' ').includes(token)
    ) {
      score += 18
    } else if (positiveWords.some(w => w === token)) {
      score += 12
    } else if (token.length >= 3 && positiveWords.some(w => w.startsWith(token))) {
      score += 6
    } else if (/\d/.test(tCompact) && positiveCompact.includes(tCompact)) {
      score += 14
    } else {
      return 0
    }
  }
  return score
}

// The tool of an entry that the person seems to mean, such as Crop image among the picture tools.
function matchingTool(item, qNorm, tokens) {
  const tools = item.appTools || []
  const previous = item.renamed && item.legacyAliases.find(name => normalizeText(name) === qNorm)
  if (previous) return item.renamed[previous]
  const words = tool => normalizeText(tool).split(' ')
  return tools.find(tool => normalizeText(tool) === qNorm) ??
    tools.find(tool => {
      // In the same order: Word to PDF is not PDF to Word.
      const places = tokens.map(token => words(tool).indexOf(token))
      return places.every((place, at) => place >= 0 && (at === 0 || place > places[at - 1]))
    }) ?? null
}

function matchUnsupported(qNorm, qCompact) {
  if (!qNorm) return []
  return unsupportedTopics.filter(topic =>
    topic.keywords.some(kw => {
      // Whole words only: “combine files” holds the letters of NEF.
      return qCompact === compactText(kw) || ` ${qNorm} `.includes(` ${normalizeText(kw)} `)
    })
  )
}

const LITTLE = new Set(['a', 'an', 'the', 'to', 'of', 'in', 'on', 'for', 'from', 'with', 'my', 'and', 'or', 'how', 'do', 'i', 'can', 'is', 'into', 'one'])

// `version` and `items` let the checks ask about an earlier release or a feature that does not exist yet.
export function searchCatalog({
  query = '', category = 'all', platform = 'all', releaseOnly = false, version = CURRENT_VERSION, items = capabilities
} = {}) {
  // The guide explains page selection for any page number.
  const qNorm = normalizeText(query).replace(/^(save (?:just )?page|delete page) [0-9]+$/, '$1')
  const qCompact = compactText(qNorm)
  const words = qNorm.split(' ').filter(Boolean)
  // “Compress a PDF to 500 KB” is about compress, PDF and 500 KB.
  const meant = words.filter(word => !LITTLE.has(word))
  const tokens = meant.length ? meant : words

  const unsupportedNotices = matchUnsupported(qNorm, qCompact)
  const supported = []
  const unavailableForPlatform = []
  const upcomingMatches = []

  for (const item of items) {
    if (category !== 'all' && item.category !== category) continue
    const score = qNorm ? scoreCapability(item, qNorm, qCompact, tokens) : 1
    if (score <= 0) continue

    const inRelease = isInRelease(item.minVersion, version)
    const enriched = {
      ...item,
      _score: score,
      matchedTool: qNorm ? matchingTool(item, qNorm, tokens) : null,
      inCurrentRelease: inRelease,
      requiresVersion: inRelease ? null : item.minVersion
    }

    if (releaseOnly && !inRelease) {
      if (qNorm) upcomingMatches.push(enriched)
      continue
    }

    if (platform !== 'all') {
      const state = item.platforms[platform] || 'unavailable'
      if (state === 'unavailable') {
        if (qNorm) {
          unavailableForPlatform.push({
            ...enriched,
            platformReason: item.platformNotes?.[platform] || `${item.name} is not available on ${platform}.`
          })
        }
        continue
      }
    }

    supported.push(enriched)
  }

  const byScore = (a, b) => b._score - a._score
  supported.sort(byScore)
  unavailableForPlatform.sort(byScore)
  upcomingMatches.sort(byScore)

  return {
    query: String(query ?? '').trim(),
    supported,
    unavailableForPlatform,
    upcomingMatches,
    unsupportedNotices
  }
}
