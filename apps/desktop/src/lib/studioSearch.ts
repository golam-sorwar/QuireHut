/**
 * Studios the Command Palette can offer beside the tools.
 * Each studio registers a provider whose list loads only when the palette first asks for it,
 * and a search that is no longer wanted stops before its rows are used.
 */
import type { IconName } from './icons';

export interface StudioEntry {
  /** Unique across providers, so the same studio is never listed twice. */
  id: string;
  name: string;
  summary: string;
  icon: IconName;
  /** The tool that opens the studio. */
  tool: string;
  /** Words that open the studio's own panel, as if they were typed into the palette. */
  phrase?: string;
  /** Other words people search for. */
  words?: string;
}

export interface StudioProvider {
  id: string;
  load: () => Promise<readonly StudioEntry[]>;
}

const providers = new Map<string, StudioProvider>();
const loaded = new Map<string, Promise<readonly StudioEntry[]>>();

/** Adds a studio provider. Registering the same id again replaces the earlier one. Returns a function that removes it. */
export function registerStudioProvider(provider: StudioProvider): () => void {
  providers.set(provider.id, provider);
  loaded.delete(provider.id);
  return () => {
    if (providers.get(provider.id) !== provider) return;
    providers.delete(provider.id);
    loaded.delete(provider.id);
  };
}

export function studioProviderIds(): string[] {
  return [...providers.keys()];
}

function entriesOf(provider: StudioProvider): Promise<readonly StudioEntry[]> {
  let pending = loaded.get(provider.id);
  if (!pending) {
    pending = Promise.resolve()
      .then(() => provider.load())
      .catch(() => {
        // An old request must not evict a replacement provider's cache.
        if (loaded.get(provider.id) === pending) loaded.delete(provider.id);
        return [];
      });
    loaded.set(provider.id, pending);
  }
  return pending;
}

const words = (s: string) => s.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];

function matches(entry: StudioEntry, asked: string[]): boolean {
  const known = words(entry.name + ' ' + (entry.words ?? ''));
  return asked.every((w) => known.some((k) => k.startsWith(w)));
}

/**
 * Studios whose name or words start with every word of the query, in registration order.
 * Nothing is loaded for an empty query. When the signal is aborted, the answer is empty
 * and a load still under way is not waited for by the caller.
 */
export async function searchStudios(query: string, signal?: AbortSignal): Promise<StudioEntry[]> {
  const asked = words(query);
  if (!asked.length || signal?.aborted) return [];
  const current = [...providers.values()];
  const lists = Promise.all(current.map(entriesOf));
  let cancel: () => void;
  const aborted = new Promise<null>((resolve) => {
    cancel = () => resolve(null);
    signal?.addEventListener('abort', cancel, { once: true });
  });
  const all = await Promise.race([lists, aborted]).finally(() => signal?.removeEventListener('abort', cancel));
  if (!all || signal?.aborted) return [];
  const seen = new Set<string>();
  return all
    .flatMap((entries, i) => {
      const source = current[i]!;
      return providers.get(source.id) === source ? entries : [];
    })
    .filter((entry) => {
      // The palette only indexes local tools. Never pass a phrase to web search.
      if (entry.tool === 'browser' || entry.tool === 'web-search' || seen.has(entry.id) || !matches(entry, asked)) return false;
      seen.add(entry.id);
      return true;
    });
}

/** Studios that ship with the app. The list is plain data and loads on the first palette search. */
registerStudioProvider({
  id: 'studios',
  load: () =>
    Promise.resolve<StudioEntry[]>([
      {
        id: 'json-studio',
        name: 'JSON Studio',
        summary: 'Format, validate, compare and convert JSON, XML and YAML',
        icon: 'braces',
        tool: 'developer-tools',
        phrase: 'json studio',
        words: 'json xml yaml formatter validator structured data',
      },
      {
        id: 'email-sandbox',
        name: 'Email Sandbox',
        summary: 'Catch and preview test emails on this computer',
        icon: 'mail',
        tool: 'developer-tools',
        phrase: 'email sandbox',
        words: 'smtp mail testing local mail catcher email preview',
      },
      {
        id: 'data-studio',
        name: 'Spreadsheet Studio',
        summary: 'Open, compare and clean spreadsheets and tables',
        icon: 'table',
        tool: 'data-studio',
        words: 'excel csv spreadsheet data table',
      },
      {
        id: 'markdown-studio',
        name: 'Markdown Studio',
        summary: 'Write and preview Markdown',
        icon: 'markdown',
        tool: 'markdown-studio',
        words: 'markdown readme',
      },
    ]),
});
