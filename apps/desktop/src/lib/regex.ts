/** The regular expression tester. Patterns run apart from the page, so that a slow one can be stopped. */

export const REGEX_TEXT_LIMIT = 1_000_000;
/** All that is listed together, so that many long matches can't fill the memory. */
const LISTED_LIMIT = 1_000_000;

export interface RegexMatchItem {
  match: string;
  index: number;
  groups: string[];
  named?: Record<string, string | undefined>;
}

export interface RegexResult {
  ok: boolean;
  matches: RegexMatchItem[];
  replacement?: string;
  /** There are more matches than are listed. */
  truncated: boolean;
  /** Only the start of the text was searched. */
  cut: boolean;
  error: string | null;
}

const failed = (error: string): RegexResult => ({ ok: false, matches: [], truncated: false, cut: false, error });

/** Bounded regex evaluation that caps pattern length, input length, and match count. */
export function testRegexBounded(pattern: string, text: string, flags = 'g', maxMatches = 200, replacement = ''): RegexResult {
  if (!pattern) return { ok: true, matches: [], truncated: false, cut: false, error: null };
  if (pattern.length > 512) return failed('Pattern exceeds 512 characters.');
  const boundedText = text.slice(0, REGEX_TEXT_LIMIT);
  const effFlags = flags.includes('g') ? flags : `${flags}g`;
  try {
    const re = new RegExp(pattern, effFlags);
    const matches: RegexMatchItem[] = [];
    let truncated = false;
    let listed = 0;
    let m: RegExpExecArray | null;
    while ((m = re.exec(boundedText)) !== null) {
      const groups = m.slice(1).map((g) => g ?? '');
      listed += groups.reduce((n, g) => n + g.length, m[0].length);
      if (listed > LISTED_LIMIT || matches.length >= maxMatches) {
        truncated = true;
        break;
      }
      matches.push({ match: m[0], index: m.index, groups, named: m.groups });
      // A Unicode expression starting inside a surrogate pair can rematch the previous position.
      if (m[0].length === 0) {
        const unicode = effFlags.includes('u') || effFlags.includes('v');
        re.lastIndex += unicode && (boundedText.codePointAt(re.lastIndex) ?? 0) > 0xffff ? 2 : 1;
      }
    }
    const result: RegexResult = { ok: true, matches, truncated, cut: text.length > boundedText.length, error: null };
    if (replacement && !truncated && !result.cut) {
      // Limit both literal expansion and replacement tokens that can repeat the entire input.
      if (replacement.length > 4096) return failed('Use up to 4,096 characters for the replacement.');
      if (/\$[\x60']/.test(replacement.replaceAll('$$', '')))
        return failed('Prefix and suffix substitutions are not supported. Use $1, $<name> or $&.');
      // A literal $< (no named groups, or escaped as $$<) can contain further substitutions.
      const tokens = replacement.match(/\$[&\d<]/g)?.length ?? 0;
      if (tokens * listed + matches.length * replacement.length + text.length > 4_000_000)
        return failed('The replacement is too large. Try a smaller selection.');
      // With named captures, a misspelled reference otherwise silently becomes empty.
      const named = matches[0]?.named;
      for (const [token, name] of replacement.matchAll(/\$(?:\$|<([^>]*)>?)/g)) {
        if (name !== undefined && (!token.endsWith('>') || (matches.length && !Object.hasOwn(named ?? {}, name))))
          return failed('Check the named group in $<name>. Use $$ for a literal dollar sign.');
      }
      re.lastIndex = 0;
      result.replacement = boundedText.replace(re, replacement);
    }
    return result;
  } catch (e) {
    return failed(e instanceof Error ? e.message : 'Invalid regular expression.');
  }
}

/** Describe common syntax only. The worker, not this guide, decides whether a pattern is valid. */
export function explainRegex(pattern: string, flags: string): string {
  const meanings: Record<string, string> = {
    '^': 'start',
    $: 'end',
    '.': 'any character except line breaks unless s is set',
    '|': 'alternative',
    '(': 'capturing group',
    '(?:': 'non-capturing group',
    '(?=': 'look ahead',
    '(?!': 'negative lookahead',
    '(?<=': 'look behind',
    '(?<!': 'negative lookbehind',
    '+': 'one or more',
    '*': 'zero or more',
    '?': 'optional',
    '\\d': 'digit',
    '\\w': 'word character',
    '\\s': 'whitespace',
    '\\b': 'word boundary',
    '\\D': 'not a digit',
    '\\W': 'non-word character',
    '\\S': 'non-whitespace',
    g: 'all matches',
    i: 'ignore case',
    m: 'line anchors',
    s: 'dot includes line breaks',
    u: 'Unicode',
    v: 'Unicode sets',
    y: 'sticky',
    d: 'capture indices',
  };
  const notes = new Set<string>(['g — all matches']);
  for (const flag of flags) if ('dgimsuvy'.includes(flag)) notes.add(`${flag} — ${meanings[flag]}`);
  if (flags.includes('v')) return [...notes, 'Unicode set syntax is not explained.'].join('\n');
  const syntax =
    /\\(?:k<[^>]+>|u\{[\da-fA-F]+\}|.)|\[(?:\\.|[^\\\]])*\]|\(\?(?:<[!=]|<[^>]+>|[!=:])|(?:\{\d+(?:,\d*)?\}|[+*?])\??|[.(^$|]/g;
  const tokens: string[] = pattern.slice(0, 512).match(syntax) ?? [];
  for (const token of tokens) {
    let note = meanings[token];
    if (token.startsWith('[')) note = token.startsWith('[^') ? 'excluded character set' : 'character set';
    else if (token.startsWith('(?<') && token.endsWith('>')) note = `named group ${token.slice(3, -1)}`;
    else if (token.startsWith('\\k<') && tokens.includes(`(?<${token.slice(3)}`)) note = `backreference to ${token.slice(3, -1)}`;
    else if (token.startsWith('\\u{') && flags.includes('u')) note = 'Unicode code point';
    else if (/^\\u\{\d+\}$/.test(token)) note = 'repeat count for the letter u';
    else if (token.startsWith('{')) note = token.endsWith('?') ? 'repeat count (lazy)' : 'repeat count';
    else if (token.endsWith('?') && token.length === 2 && !token.startsWith('\\')) note = `${meanings[token[0]!]} (lazy)`;
    if (note) notes.add(`${token} — ${note}`);
  }
  return [...notes].join('\n');
}

export function regexAssertions(result: RegexResult, count: string, first: string): string {
  if (!count && !first) return '';
  if (!result.ok || result.cut || result.truncated) return 'Incomplete search. Assertions not checked.';
  if (count && !/^\d+$/.test(count)) return 'Enter a whole number for the match count.';
  const checks = [];
  if (count) checks.push({ name: 'Match count', pass: result.matches.length === Number(count) });
  if (first) checks.push({ name: 'First match', pass: result.matches[0]?.match === first });
  return [
    `${checks.filter((c) => c.pass).length} of ${checks.length} passed`,
    ...checks.map((c) => `${c.name}: ${c.pass ? 'Pass' : 'Fail'}`),
  ].join(' · ');
}

/**
 * Runs a pattern in a worker and gives up after `limit` milliseconds. `stop` ends it early,
 * and then the answer never comes.
 */
export function lookRegex(
  pattern: string,
  text: string,
  flags: string,
  limit = 2000,
  replacement = '',
): { answer: Promise<RegexResult>; stop: () => void } {
  let stop = () => {};
  const answer = new Promise<RegexResult>((done) => {
    let worker: Worker;
    try {
      worker = new Worker(new URL('./regex.worker.ts', import.meta.url), { type: 'module' });
    } catch {
      done(failed('Patterns can’t be run here.'));
      return;
    }
    const clock = setTimeout(() => end(failed('This pattern takes too long. Try a simpler one.')), limit);
    stop = () => {
      clearTimeout(clock);
      worker.terminate();
    };
    const end = (result: RegexResult) => {
      stop();
      done(result);
    };
    worker.onmessage = (e: MessageEvent<RegexResult>) => end(e.data);
    worker.onerror = () => end(failed('The pattern could not be run.'));
    // One character beyond each limit lets the worker reject oversized input without cloning it all.
    worker.postMessage({
      pattern: pattern.slice(0, 513),
      text: text.slice(0, REGEX_TEXT_LIMIT + 1),
      flags: flags.slice(0, 16),
      replacement: replacement.slice(0, 4097),
    });
  });
  return { answer, stop: () => stop() };
}
