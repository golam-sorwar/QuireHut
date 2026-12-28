import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';

const bridge = vi.hoisted(() => ({ calls: [] as [string, unknown][] }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: (name: string, args: unknown) => {
    bridge.calls.push([name, args]);
    return Promise.resolve(name === 'history' ? [] : null);
  },
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
}));

import App from '@/App.vue';
import CommandPalette from '@/components/CommandPalette.vue';
import { FRESH_HOME, KEPT_HOME } from '@/lib/navigate';
import { findAnything, searchTools } from '@/lib/search';
import * as store from '@/lib/store';
import { homeTools } from '@/lib/tools';
import HomeView from '@/views/HomeView.vue';
import ToolsView from '@/views/ToolsView.vue';

/** 100 everyday phrases and the tool ID expected first on Home, All tools, and Quick Search. */
const EVERYDAY_PHRASES: readonly (readonly [string, string])[] = [
  // FX-2 specific fixes
  ['bank statement', 'pdf-to-excel'],
  ['bank statements', 'pdf-to-excel'],
  ['remove duplicates', 'data-studio'],
  ['find duplicates', 'data-studio'],
  ['deduplicate', 'data-studio'],
  ['excel', 'data-studio'],
  ['csv', 'data-studio'],
  ['spreadsheet', 'data-studio'],
  ['tsv', 'data-studio'],
  ['xlsx', 'data-studio'],
  ['read word', 'document-studio'],
  ['open word', 'document-studio'],
  ['chart', 'markdown-studio'],
  ['charts', 'markdown-studio'],
  ['diagram', 'markdown-studio'],
  ['diagrams', 'markdown-studio'],
  ['flowchart', 'markdown-studio'],
  ['mermaid', 'markdown-studio'],
  // PDF editing and reading
  ['edit pdf', 'edit-pdf'],
  ['read pdf', 'view-pdf'],
  ['print pdf', 'view-pdf'],
  ['read aloud', 'view-pdf'],
  ['add text to pdf', 'add-content'],
  ['add signature', 'add-content'],
  ['draw signature', 'add-content'],
  ['sign pdf', 'sign'],
  ['digital sign', 'sign'],
  ['certificate sign', 'sign'],
  ['highlight', 'annotate'],
  ['fill form', 'fill-form'],
  ['fill in form', 'fill-form'],
  ['complete application form', 'fill-form'],
  ['build a form', 'build-form'],
  ['redact', 'redact'],
  ['black out text', 'redact'],
  ['censor names', 'redact'],
  ['hide text', 'redact'],
  // Organise PDF
  ['merge pdf', 'merge'],
  ['combine two pdfs', 'merge'],
  ['join pdf files', 'merge'],
  ['split pdf', 'split'],
  ['separate pdf pages', 'split'],
  ['remove pages', 'remove-pages'],
  ['delete blank pages', 'remove-pages'],
  ['rotate pdf', 'rotate-pdf'],
  ['flip pdf', 'rotate-pdf'],
  ['organise pages', 'organise'],
  ['reorder pages', 'organise'],
  ['crop pdf', 'crop-pdf'],
  ['page numbers', 'number-pages'],
  ['extract pages', 'extract'],
  // Compress & protect & repair
  ['compress pdf', 'compress-pdf'],
  ['make pdf smaller', 'compress-pdf'],
  ['shrink pdf', 'compress-pdf'],
  ['reduce pdf size', 'compress-pdf'],
  ['password protect pdf', 'protect'],
  ['lock pdf', 'protect'],
  ['encrypt pdf', 'protect'],
  ['unlock pdf', 'unlock'],
  ['remove password from pdf', 'unlock'],
  ['repair pdf', 'repair-pdf'],
  ['fix broken pdf', 'repair-pdf'],
  ['compare pdf', 'compare'],
  ['check signature', 'check'],
  // Conversions
  ['pdf to word', 'pdf-to-word'],
  ['convert pdf to word', 'pdf-to-word'],
  ['pdf to excel', 'pdf-to-excel'],
  ['pdf to csv', 'pdf-to-csv'],
  ['pdf to jpg', 'pdf-to-jpg'],
  ['pdf to png', 'pdf-to-png'],
  ['pdf to text', 'pdf-to-text'],
  ['word to pdf', 'office-to-pdf'],
  ['docx to pdf', 'office-to-pdf'],
  ['excel to pdf', 'sheets-to-pdf'],
  ['csv to pdf', 'sheets-to-pdf'],
  ['powerpoint to pdf', 'slides-to-pdf'],
  ['markdown to pdf', 'markdown-to-pdf'],
  ['images to pdf', 'images-to-pdf'],
  ['jpg to pdf', 'images-to-pdf'],
  ['scan to pdf', 'scan'],
  ['scan document', 'scan'],
  ['ocr', 'ocr'],
  ['make pdf searchable', 'ocr'],
  // Images
  ['resize image', 'resize-image'],
  ['passport photo', 'resize-image'],
  ['compress image', 'compress-image'],
  ['make photo smaller', 'compress-image'],
  ['crop image', 'crop-image'],
  ['rotate image', 'rotate-image'],
  ['remove background', 'remove-background'],
  ['convert image', 'convert'],
  ['remove exif', 'image-privacy'],
  // Media, capture, files, batch, developer
  ['make video smaller', 'convert-video'],
  ['video to audio', 'convert-audio'],
  ['screenshot', 'capture'],
  ['screen record', 'capture'],
  ['color picker', 'capture'],
  ['unzip', 'files'],
  ['batch rename', 'files'],
  ['format json', 'developer-tools'],
];

beforeEach(() => {
  store.tabs.splice(1);
  store.activeId.value = 'home';
  bridge.calls.length = 0;
  store.settings.favourites = ['edit-pdf', 'merge', 'compress-pdf', 'resize-image', 'compress-image', 'convert'];
  store.settings.pins = [];
});

describe('FX-2 everyday confusion fixes', () => {
  it('has exactly 100 everyday phrases passing on Home, All tools, and quick search', () => {
    expect(EVERYDAY_PHRASES).toHaveLength(100);
    for (const [phrase, expectedId] of EVERYDAY_PHRASES) {
      expect(searchTools(phrase)[0]?.id, `All tools: "${phrase}"`).toBe(expectedId);
      const top = findAnything(phrase).rows[0];
      expect(top && 'tool' in top ? top.tool.id : undefined, `Home / Quick Search: "${phrase}"`).toBe(expectedId);
    }
  });

  it('shows the same first result in the Home, All tools, and Command Palette views', async () => {
    const home = mount(HomeView);
    const all = mount(ToolsView);
    const quick = mount(CommandPalette, { global: { stubs: { ModalDialog: { template: '<div><slot /></div>' } } } });
    try {
      for (const [phrase, expectedLabel] of [
        ['bank statement', 'PDF to Excel'],
        ['remove duplicates', 'Spreadsheet Studio'],
        ['excel', 'Spreadsheet Studio'],
        ['csv', 'Spreadsheet Studio'],
        ['read word', 'Document Studio'],
        ['chart', 'Markdown Studio'],
        ['diagram', 'Markdown Studio'],
      ] as const) {
        await home.get('input[type="search"]').setValue(phrase);
        await all.get('input[type="search"]').setValue(phrase);
        await quick.get('input').setValue(phrase);
        await flushPromises();
        expect(home.get('#home-results .card strong').text(), `Home: ${phrase}`).toBe(expectedLabel);
        expect(all.get('.card strong').text(), `All tools: ${phrase}`).toBe(expectedLabel);
        expect(quick.get('li[role="option"] strong').text(), `Palette: ${phrase}`).toBe(expectedLabel);
      }
    } finally {
      home.unmount();
      all.unmount();
      quick.unmount();
    }
  });

  it('opens CSV and Excel files from Recent inside QuireHut instead of an external app', async () => {
    for (const name of ['ledger.csv', 'budget.xlsx', 'prices.xls', 'sheet.ods', 'data.tsv']) {
      const file = { handle: `h-${name}`, name, bytes: 120, revision: '1', info: null, error: null } as OpenedFile;
      await store.reopen({ id: name, name, folder: 'Docs', at: 1, what: 'opened', file });
      expect(store.tabs.at(-1)).toMatchObject({ kind: 'tool', tool: 'data-studio', title: name });
    }
    expect(bridge.calls.some(([cmd]) => cmd === 'openFile')).toBe(false);
  });

  it('names tool tabs after their file, or "3 files" when several files are opened', () => {
    const a = { handle: 'a', name: 'Proposal.docx', bytes: 10, revision: '1', info: null, error: null } as OpenedFile;
    const b = { handle: 'b', name: 'Invoice.docx', bytes: 10, revision: '1', info: null, error: null } as OpenedFile;
    const c = { handle: 'c', name: 'Budget.xlsx', bytes: 10, revision: '1', info: null, error: null } as OpenedFile;
    store.openTool('office-to-pdf', [a]);
    store.openTool('office-to-pdf', [b]);
    store.openTool('office-to-pdf', [a, b, c]);
    const titles = store.tabs.filter((t) => t.kind === 'tool').map((t) => t.title);
    expect(titles).toEqual(['Proposal.docx', 'Invoice.docx', '3 files']);
  });

  it('accepts the first keystroke as soon as quick search opens', async () => {
    const w = mount(App, { attachTo: document.body });
    try {
      store.palette.value = true;
      await w.vm.$nextTick();
      expect(document.querySelector('[aria-modal=true] input[aria-label="Search tools"]')).not.toBeNull();
    } finally {
      store.palette.value = false;
      w.unmount();
    }
  });

  it('moves keyboard focus to the visible heading instead of the whole main container', async () => {
    const w = mount(App, { attachTo: document.body });
    try {
      store.show('tools');
      await flushPromises();
      expect(document.activeElement?.tagName).toBe('H1');
      expect(document.activeElement?.textContent).toContain('All tools');
    } finally {
      w.unmount();
    }
  });

  it('adds Data Studio to fresh Home while keeping old favourites and pins unchanged', () => {
    expect(FRESH_HOME).toContain('data-studio');
    expect(homeTools([], 'fresh').popular.map((t) => t.id)).toContain('data-studio');
    expect(homeTools([], 'kept').popular.map((t) => t.id)).toEqual([...KEPT_HOME]);
    store.settings.favourites = ['merge', 'split'];
    store.settings.pins = ['edit-pdf'];
    expect(homeTools(store.settings.favourites, 'kept').chosen.map((t) => t.id)).toEqual(['merge', 'split']);
    expect(store.settings.pins).toEqual(['edit-pdf']);
  });
});
