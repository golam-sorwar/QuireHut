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

/** The offline demonstration has no model or network access. Preserve paragraph separators. */
export function previewRewrite({ text, action }: RewriteRequest, signal: AbortSignal): Promise<string> {
  return new Promise((resolve, reject) => {
    if (signal.aborted || reviewIssue(text)) return reject(new Error('Choose a different selection.'));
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
