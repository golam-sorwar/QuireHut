import { native, rewriteOffline } from './bridge';

/** Only this request crosses the writing adapter boundary. The editor keeps its own selection. */
export type RewriteRequest = { text: string; action: 'rewrite' | 'shorten' };
export interface WritingSelection {
  text: string;
  current: () => boolean;
  canReplace?: (replacement: string) => boolean;
  replace: (replacement: string) => boolean;
}

// Bound synchronous review work. A larger selection must be narrowed explicitly.
export const selectionLimit = 16_384;
export const resultLimit = 2 * selectionLimit;
export const shorterSelection = 'Select a shorter passage. The offline preview reviews up to 16,384 text units at once.';

export function reviewIssue(text: string): string {
  if (text.length > selectionLimit) return shorterSelection;
  if (!text.trim()) return 'Select some words in the draft first.';
  if (/\b(?:password|bearer|auth[_ -]?token|api[_ -]?key|passcode|otp|card number)(?:\s*[:=]\s*|\s+)\S+/i.test(text))
    return 'This looks like a private code or credential. Remove it from your selection first.';
  return '';
}

/** Basic edits run without a model or network access. Preserve paragraph separators. */
export function previewRewrite({ text, action }: RewriteRequest, signal: AbortSignal): Promise<string> {
  if (signal.aborted || reviewIssue(text)) return Promise.reject(new Error('Choose a different selection.'));
  if (native) {
    return rewriteOffline(text, action).then((result) => {
      if (signal.aborted) throw new DOMException('Cancelled', 'AbortError');
      if (!result.trim() || result.length > resultLimit) throw new Error('Invalid suggestion.');
      return result;
    });
  }
  // The development page has no native host. A failed native request never retries here.
  if (!import.meta.env.DEV) return Promise.reject(new Error('Writing Assistant is unavailable.'));
  return new Promise((resolve, reject) => {
    const cancel = () => {
      clearTimeout(timer);
      reject(new DOMException('Cancelled', 'AbortError'));
    };
    const timer = window.setTimeout(() => {
      signal.removeEventListener('abort', cancel);
      const rewritten = text.replace(/[^\r\n]+/g, (line) => {
        if (/[<>`]|:\/\/|\w@\w/.test(line)) return line;
        const phrase = action === 'shorten' ? 'Please ' : 'Could you please ';
        return line
          .replace(/^(\s*)(?:can|could) you please +/i, '$1' + phrase)
          .replace(/^(\s*)(?:i would like to ask you to|please kindly) +/i, '$1Please ')
          .replace(
            /(^|\s)(monday|tuesday|wednesday|thursday|friday|saturday|sunday)(?=\s|$|[!?,.;:](?:\s|$))/g,
            (_, space: string, day: string) => space + day[0]!.toUpperCase() + day.slice(1),
          )
          .replace(/^(\s*)([a-z])(?=[a-z]+(?:\s|$|[!?,.;:](?:\s|$)))/, (_, space: string, c: string) => space + c.toUpperCase())
          .replace(/^(\s*Could you please .*[\p{L}\d])(\s*)$/u, '$1?$2');
      });
      if (rewritten.length > resultLimit) reject(new Error('The suggestion is too long.'));
      else resolve(rewritten);
    }, 0);
    signal.addEventListener('abort', cancel, { once: true });
  });
}

/** Surface changed details for human review, including edits made in the suggestion box. */
export function changedDetails(original: string, suggestion: string): string[] {
  const tokens = (s: string) =>
    (s.replace(/^(?:Could you please|Please|Can you please) +/gm, '').match(/`[^`\r\n]+`|\S+/g) ?? []).filter((t) =>
      /[\d\p{Sc}\p{Lu}@_`]|:\/\//u.test(t),
    );
  const before = tokens(original),
    after = tokens(suggestion);
  const review = new Set<string>();
  for (let i = 0; i < Math.max(before.length, after.length); i++) {
    const old = before[i],
      next = after[i];
    if (old === next) continue;
    if (old) review.add(old);
    if (next) review.add(next);
  }
  return [...review];
}

export interface DiffPart {
  kind: 'same' | 'del' | 'ins';
  text: string;
}

/** Lightweight word-level diff for accessible suggestion review (bounded). */
export function wordDiff(before: string, after: string): DiffPart[] {
  if (!after || before === after) return [];
  const a = before.split(/(\s+)/);
  const b = after.split(/(\s+)/);
  const n = a.length,
    m = b.length;
  if (n * m > 120_000) {
    return [
      { kind: 'del', text: before },
      { kind: 'same', text: ' ' },
      { kind: 'ins', text: after },
    ];
  }
  const dp: Uint16Array[] = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      dp[i]![j] = a[i] === b[j] ? dp[i + 1]![j + 1]! + 1 : Math.max(dp[i + 1]![j]!, dp[i]![j + 1]!);
    }
  }
  const parts: DiffPart[] = [];
  let i = 0,
    j = 0;
  const push = (kind: DiffPart['kind'], text: string) => {
    if (!text) return;
    const prev = parts[parts.length - 1];
    if (prev && prev.kind === kind) prev.text += text;
    else parts.push({ kind, text });
  };
  while (i < n || j < m) {
    if (i < n && j < m && a[i] === b[j]) {
      push('same', a[i]!);
      i++;
      j++;
    } else if (j < m && (i === n || dp[i]![j + 1]! >= dp[i + 1]![j]!)) {
      push('ins', b[j++]!);
    } else {
      push('del', a[i++]!);
    }
  }
  return parts;
}
