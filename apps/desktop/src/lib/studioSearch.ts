/**
 * Studios the Command Palette can offer beside the tools.
 * Each studio registers a provider whose list loads only when the palette first asks for it,
 * and a search that is no longer wanted stops before its rows are used.
 */
import type { IconName } from './icons';
import { toolById } from './tools';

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

interface Registration {
  id: string;
  load: StudioProvider['load'];
  pending?: Promise<readonly StudioEntry[]>;
  cancel?: () => void;
}

const providers = new Map<string, Registration>();

/** Adds a studio provider. Registering the same id again replaces the earlier one. Returns a function that removes it. */
export function registerStudioProvider(provider: StudioProvider): () => void {
  const { id } = provider;
  // Each registration has its own lifetime, even when the same object is registered again.
  const current: Registration = { id, load: () => provider.load() };
  providers.get(id)?.cancel?.();
  providers.set(id, current);
  return () => {
    if (providers.get(id) !== current) return;
    current.cancel?.();
    providers.delete(id);
  };
}

export function studioProviderIds(): string[] {
  return [...providers.keys()];
}

function entriesOf(provider: Registration): Promise<readonly StudioEntry[]> {
  if (provider.pending) return provider.pending;
  provider.pending = new Promise<readonly StudioEntry[]>((resolve) => {
    provider.cancel = () => resolve([]);
    Promise.resolve()
      .then(() => (providers.get(provider.id) === provider ? provider.load() : []))
      .then(resolve, () => {
        delete provider.pending;
        resolve([]);
      });
  });
  return provider.pending;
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
      if (entry.tool === 'browser' || entry.tool === 'web-search' || !toolById(entry.tool)) return false;
      if (seen.has(entry.id) || !matches(entry, asked)) return false;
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
        id: 'api-studio',
        name: 'API Studio',
        summary: 'Build and test requests, import collections and set up a local mock server',
        icon: 'code',
        tool: 'developer-tools',
        phrase: 'api studio',
        words: 'postman http rest client mock server requests collections',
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
        words: 'excel csv spreadsheet data table compare two files',
      },
      {
        id: 'document-studio',
        name: 'Document Studio',
        summary: 'Read documents and save a copy',
        icon: 'doc',
        tool: 'document-studio',
        words: 'word docx office odt rtf presentation mail merge letters',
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
