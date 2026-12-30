// Pure, deterministic capability search and platform filtering engine.
// Tested directly by docs/.vitepress/check.mjs and used by FeatureExplorer.vue.
import { capabilities, unsupportedTopics } from './catalog.js'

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
  const kwNorms = item.keywords.map(normalizeText)
  const kwCompacts = item.keywords.map(compactText)
  const summaryNorm = normalizeText(item.summary)
  const ioNorm = normalizeText(item.inputsOutputs)
  const pathNorm = normalizeText(item.path)

  // Exact full match on name, id or keyword ranks strictly first.
  if (nameNorm === qNorm || nameCompact === qCompact || idNorm === qNorm) return 100
  if (kwNorms.includes(qNorm) || kwCompacts.includes(qCompact)) return 90

  // Starts-with match on name or keyword.
  if (nameNorm.startsWith(qNorm) || kwNorms.some(k => k.startsWith(qNorm))) return 75

  // Multi-word / compact token matching across POSITIVE fields only (never limitation prose!).
  const positiveHay = [nameNorm, idNorm, ...kwNorms, summaryNorm, ioNorm, pathNorm].join(' ')
  const positiveCompact = compactText(positiveHay)
  if (qCompact.length >= 3 && positiveCompact.includes(qCompact)) {
    // Prefer whole-word boundary matches in name/keywords over substring inside another word (e.g. "print" != "printed").
    const wordRe = new RegExp(`(?:^|\\s)${qNorm.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?:$|\\s)`)
    if (wordRe.test(nameNorm) || kwNorms.some(k => wordRe.test(k))) return 65
    if (kwCompacts.some(k => k === qCompact || k.startsWith(qCompact))) return 60
    if (wordRe.test(positiveHay)) return 45
    // Allow compact unit match like "500kb" against "500 kb" or "600x600".
    if (/\d/.test(qCompact)) return 55
  }

  // Every query token must match as a word prefix (not an accidental substring inside a different word).
  const positiveWords = positiveHay.split(' ').filter(Boolean)
  let score = 0
  for (const token of tokens) {
    const tCompact = token.replace(/\s+/g, '')
    if (kwNorms.some(k => k === token || k.split(' ').includes(token)) || nameNorm.split(' ').includes(token)) {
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

function matchUnsupported(qNorm, qCompact) {
  if (!qNorm) return []
  return unsupportedTopics.filter(topic =>
    topic.keywords.some(kw => {
      const kNorm = normalizeText(kw)
      const kCompact = compactText(kw)
      return qNorm === kNorm || qCompact === kCompact || qNorm.includes(kNorm) || (kCompact.length >= 3 && qCompact.includes(kCompact))
    })
  )
}

export function searchCatalog({ query = '', category = 'all', platform = 'all' } = {}) {
  const qNorm = normalizeText(query)
  const qCompact = compactText(query)
  const tokens = qNorm ? qNorm.split(' ').filter(Boolean) : []

  const unsupportedNotices = matchUnsupported(qNorm, qCompact)
  const supported = []
  const unavailableForPlatform = []
  const upcomingMatches = []

  for (const item of capabilities) {
    if (category !== 'all' && item.category !== category) continue
    const score = qNorm ? scoreCapability(item, qNorm, qCompact, tokens) : 1
    if (score <= 0) continue

    if (item.status === 'upcoming') {
      // Surface upcoming features when explicitly searched, or separately when browsing.
      upcomingMatches.push({ ...item, _score: score })
      continue
    }

    if (platform !== 'all') {
      const state = item.platforms[platform] || 'unavailable'
      if (state === 'unavailable') {
        if (qNorm) {
          unavailableForPlatform.push({
            ...item,
            _score: score,
            platformReason: item.platformNotes?.[platform] || `${item.name} is not available on ${platform}.`
          })
        }
        continue
      }
    }

    supported.push({ ...item, _score: score })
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
