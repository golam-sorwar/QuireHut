import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { JobRequest } from '@/bindings/JobRequest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import {
  buildMergePlan,
  defaultSlots,
  expectedMergePages,
  formatPageSequence,
  isExpandablePdf,
  movePageSlot,
  pageSelectionSummary,
  togglePageSlot,
  type MergePageSlot,
} from '@/lib/mergePages';
import { tools, type Tool } from '@/lib/tools';

const calls: { name: string; args?: Record<string, unknown> }[] = [];

vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: vi.fn(async (name: string, args?: Record<string, unknown>) => {
    calls.push({ name, args });
    if (name === 'open') {
      const h = String(args?.handle ?? '');
      const pages = pdfPageCounts.get(h) ?? 2;
      return {
        session: `sess-${h}`,
        name: `${h}.pdf`,
        bytes: 1024,
        version: 1,
        dirty: false,
        samePages: true,
        warnings: [],
        undo: null,
        redo: null,
        info: {
          type: 'pdf',
          pages: Array.from({ length: pages }, (_, i) => ({
            width: 595,
            height: 842,
            rotation: 0,
            label: String(i + 1),
          })),
        },
      };
    }
    if (name === 'start') return 'job-merge-1';
    if (name === 'snapshot') {
      return {
        id: 'job-merge-1',
        state: 'completed',
        items: [],
      };
    }
    return null;
  }),
  draw: vi.fn(async () => ({
    width: 10,
    height: 10,
    full: [10, 10],
    warnings: [],
    data: new Uint8ClampedArray(400),
  })),
}));

import ToolView from '@/views/ToolView.vue';

const pdfPageCounts = new Map<string, number>();

function makePdf(handle: string, name: string, pages: number): OpenedFile {
  pdfPageCounts.set(handle, pages);
  return {
    handle,
    revision: '1',
    name,
    bytes: pages * 12_000,
    error: null,
    info: {
      type: 'pdf',
      pages: Array.from({ length: pages }, (_, i) => ({
        width: 595,
        height: 842,
        rotation: 0,
        label: String(i + 1),
      })),
      version: '1.7',
      title: null,
      author: null,
      subject: null,
      keywords: null,
      language: null,
      encrypted: false,
      mayEdit: true,
      signed: false,
      tagged: false,
      formFields: 0,
      xfa: false,
      scripts: 0,
      attachments: [],
      layers: [],
      fonts: [],
      outline: [],
    },
  };
}

function makeImage(handle: string, name: string): OpenedFile {
  return {
    handle,
    revision: '1',
    name,
    bytes: 48_000,
    error: null,
    info: {
      type: 'image',
      format: 'png',
      width: 800,
      height: 600,
      orientation: 1,
      ppi: 72,
      channels: 3,
      bitDepth: 8,
      alpha: false,
      frames: 1,
      profile: null,
      metadata: [],
      hasGps: false,
      extensionMismatch: false,
      pageSizes: [],
    },
  };
}

const mergeTool = tools.find((t): t is Extract<Tool, { view: 'form' }> => t.id === 'merge' && t.view === 'form')!;

describe('mergePages pure helpers', () => {
  it('formats ordered page sequences and returns all for natural order', () => {
    expect(formatPageSequence([1, 2, 3], 3)).toBe('all');
    expect(formatPageSequence([1, 3, 4, 5], 5)).toBe('1,3-5');
    expect(formatPageSequence([3, 1, 2], 3)).toBe('3,1-2');
    expect(formatPageSequence([2, 1], 2)).toBe('2,1');
    expect(formatPageSequence([], 4)).toBe('');
  });

  it('leaves the merge plan untouched when no file has custom page choices', () => {
    const files = [makePdf('a', 'a.pdf', 3), makePdf('b', 'b.pdf', 2)];
    const base = mergeTool.build({ outline: true, even: false, paper: 'original' }, files);
    const plan = buildMergePlan(base, files, {});
    expect(plan).toBe(base);
    expect(expectedMergePages(files, {})).toBe(5);
  });

  it('builds an assemble plan for a 5-file merge with 2 pages omitted, preserving order, bookmarks, and page count', () => {
    const files = [
      makePdf('f1', 'cover.pdf', 2),
      makePdf('f2', 'intro.pdf', 4),
      makePdf('f3', 'report.pdf', 3),
      makePdf('f4', 'appendix.pdf', 3),
      makePdf('f5', 'closing.pdf', 2),
    ];
    // Omit page 2 from intro.pdf (4 -> 3) and page 3 from appendix.pdf (3 -> 2): 14 - 2 = 12 pages.
    const selections: Record<string, MergePageSlot[]> = {
      f2: togglePageSlot(defaultSlots(4), 1),
      f4: togglePageSlot(defaultSlots(3), 2),
    };
    const base = mergeTool.build({ outline: true, even: false, paper: 'original' }, files);
    const plan = buildMergePlan(base, files, selections);

    expect(plan.combine).toBe(true);
    expect(plan.steps).toHaveLength(1);
    expect(plan.steps[0]).toMatchObject({
      op: 'assemble',
      outlinePerSource: true,
      padToEven: false,
      items: [
        { input: 0, pages: 'all', rotate: 0 },
        { input: 1, pages: '1,3-4', rotate: 0 },
        { input: 2, pages: 'all', rotate: 0 },
        { input: 3, pages: '1-2', rotate: 0 },
        { input: 4, pages: 'all', rotate: 0 },
      ],
    });
    expect(expectedMergePages(files, selections, false)).toBe(12);
    // With padToEven: cover (2) + intro (3 -> +1 = 6) + report (3 -> +1 = 10) + appendix (2 = 12) + closing (2 = 14)
    expect(expectedMergePages(files, selections, true)).toBe(14);
  });

  it('handles per-file reordering, omitting all pages of one file, and mixed picture inputs', () => {
    const pdf = makePdf('p1', 'notes.pdf', 3);
    const emptyPdf = makePdf('p2', 'skip.pdf', 2);
    const pic = makeImage('img1', 'diagram.png');
    expect(isExpandablePdf(pdf)).toBe(true);
    expect(isExpandablePdf(pic)).toBe(false);

    const reordered = movePageSlot(defaultSlots(3), 2, 0); // [3, 1, 2]
    expect(pageSelectionSummary(pdf, reordered)).toMatchObject({
      custom: true,
      kept: 3,
      omitted: 0,
      reordered: true,
      buttonLabel: 'Reordered',
    });

    const allOmitted = togglePageSlot(togglePageSlot(defaultSlots(2), 0), 1);
    const files = [pdf, emptyPdf, pic];
    const selections = { p1: reordered, p2: allOmitted };
    const base = mergeTool.build({ outline: true, even: false, paper: 'a4' }, files);
    const plan = buildMergePlan(base, files, selections);

    expect(plan.steps[0]).toMatchObject({
      op: 'assemble',
      outlinePerSource: true,
      items: [
        { input: 0, pages: '3,1-2', rotate: 0 },
        { input: 2, pages: 'all', rotate: 0 },
      ],
    });
    expect(expectedMergePages(files, selections)).toBe(4);
  });
});

describe('Merge PDF with page selection UI', () => {
  beforeEach(() => {
    calls.length = 0;
    pdfPageCounts.clear();
  });

  function mountMerge(files: OpenedFile[], values: Record<string, boolean | string> = {}) {
    return mount(ToolView, {
      props: {
        id: 'tab-merge',
        tool: mergeTool,
        files,
        values,
      },
      global: {
        stubs: {
          TileSurface: {
            template: '<div class="tile-stub" :data-page="page" />',
            props: ['page', 'session', 'version', 'width', 'height', 'zoom', 'label'],
          },
          FileThumb: { template: '<span class="thumb-stub" />' },
        },
      },
    });
  }

  it('keeps the simple file list collapsed by default and merges identically when unchanged', async () => {
    const files = [makePdf('a', 'first.pdf', 3), makePdf('b', 'second.pdf', 2)];
    const w = mountMerge(files);
    await flushPromises();

    // Collapsed by default: no page picker panel rendered and no viewer session opened.
    expect(w.find('.sheetart').exists()).toBe(false);
    expect(w.find('.merge-pages').exists()).toBe(false);
    expect(calls.filter((c) => c.name === 'open')).toHaveLength(0);

    const toggles = w.findAll('button.merge-pages-btn');
    expect(toggles).toHaveLength(2);
    expect(toggles.every((b) => b.attributes('aria-expanded') === 'false')).toBe(true);
    expect(toggles[0]!.text()).toContain('Choose pages');

    // Running merge without expanding produces the exact default assemble operation.
    await w.get('form').trigger('submit');
    await flushPromises();
    const startCall = calls.find((c) => c.name === 'start');
    expect(startCall).toBeDefined();
    const req = startCall!.args?.request as JobRequest;
    expect(req.combine).toBe(true);
    expect(req.steps[0]).toMatchObject({
      op: 'assemble',
      outlinePerSource: true,
      items: [
        { input: 0, pages: 'all', rotate: 0 },
        { input: 1, pages: 'all', rotate: 0 },
      ],
    });

    w.unmount();
  });

  it('expands a PDF to omit and reorder pages via buttons and keyboard, and closes sessions on hide', async () => {
    const files = [makePdf('a', 'chapter.pdf', 3), makePdf('b', 'ending.pdf', 2)];
    const w = mountMerge(files);
    await flushPromises();

    const expandFirst = w.get('button[aria-label="Choose pages in chapter.pdf"]');
    await expandFirst.trigger('click');
    await flushPromises();

    expect(expandFirst.attributes('aria-expanded')).toBe('true');
    expect(w.find('.merge-pages').exists()).toBe(true);
    expect(calls.some((c) => c.name === 'open' && c.args?.handle === 'a')).toBe(true);

    // Omit page 2 of chapter.pdf.
    const page2Box = w.get('input[aria-label="Include page 2 of chapter.pdf"]');
    await page2Box.trigger('change');
    await flushPromises();

    expect(expandFirst.text()).toContain('2 of 3 pages');
    expect(w.text()).toContain('Omitted');

    // Move page 3 earlier with the button (slots become [1, 3, 2(omitted)] -> kept [1, 3]).
    const move3Earlier = w.get('button[aria-label="Move page 3 earlier in chapter.pdf"]');
    await move3Earlier.trigger('click');
    await flushPromises();

    // Move page 3 earlier again via Alt+ArrowLeft keyboard shortcut (slots become [3, 1, 2(omitted)] -> kept [3, 1]).
    const cards = w.findAll('.page-card');
    expect(cards[1]!.text()).toContain('Page 3');
    await cards[1]!.trigger('keydown', { key: 'ArrowLeft', altKey: true });
    await flushPromises();

    expect(expandFirst.text()).toContain('2 of 3 · reordered');

    // Collapse chapter.pdf and verify the viewer session is closed cleanly.
    const hideBtn = w.get('button[aria-label="Hide pages for chapter.pdf"]');
    await hideBtn.trigger('click');
    await flushPromises();

    expect(w.find('.merge-pages').exists()).toBe(false);
    expect(calls.some((c) => c.name === 'close' && c.args?.session === 'sess-a')).toBe(true);

    // Custom selection persists after collapsing and is submitted on Merge.
    await w.get('form').trigger('submit');
    await flushPromises();
    const req = calls.find((c) => c.name === 'start')!.args?.request as JobRequest;
    expect(req.steps[0]).toMatchObject({
      op: 'assemble',
      outlinePerSource: true,
      items: [
        { input: 0, pages: '3,1', rotate: 0 },
        { input: 1, pages: 'all', rotate: 0 },
      ],
    });

    w.unmount();
  });

  it('runs a 5-file merge with 2 pages omitted and preserves bookmarks, order, and expected page count', async () => {
    const files = [
      makePdf('f1', 'one.pdf', 3),
      makePdf('f2', 'two.pdf', 4),
      makePdf('f3', 'three.pdf', 2),
      makePdf('f4', 'four.pdf', 3),
      makePdf('f5', 'five.pdf', 2),
    ];
    const w = mountMerge(files);
    await flushPromises();

    // Expand file 2 (4 pages), omit page 2, and move page 4 before page 3 -> kept [1, 4, 3].
    await w.get('button[aria-label="Choose pages in two.pdf"]').trigger('click');
    await flushPromises();
    await w.get('input[aria-label="Include page 2 of two.pdf"]').trigger('change');
    await w.get('button[aria-label="Move page 4 earlier in two.pdf"]').trigger('click');
    await flushPromises();

    // Expand file 4 (3 pages) and omit page 3 -> kept [1, 2].
    await w.get('button[aria-label="Choose pages in four.pdf"]').trigger('click');
    await flushPromises();
    await w.get('input[aria-label="Include page 3 of four.pdf"]').trigger('change');
    await flushPromises();

    // 14 total pages - 2 omitted = 12 pages shown in the inspector summary.
    expect(w.text()).toContain('Merged PDF: 12 pages');

    await w.get('form').trigger('submit');
    await flushPromises();

    const startCall = calls.find((c) => c.name === 'start');
    expect(startCall).toBeDefined();
    const req = startCall!.args?.request as JobRequest;
    expect(req.inputs.map((i) => i.handle)).toEqual(['f1', 'f2', 'f3', 'f4', 'f5']);
    expect(req.combine).toBe(true);
    expect(req.steps[0]).toMatchObject({
      op: 'assemble',
      outlinePerSource: true,
      items: [
        { input: 0, pages: 'all', rotate: 0 },
        { input: 1, pages: '1,4,3', rotate: 0 },
        { input: 2, pages: 'all', rotate: 0 },
        { input: 3, pages: '1-2', rotate: 0 },
        { input: 4, pages: 'all', rotate: 0 },
      ],
    });

    // Unmounting closes all expanded viewer sessions.
    w.unmount();
    await flushPromises();
    const closed = calls.filter((c) => c.name === 'close').map((c) => c.args?.session);
    expect(closed).toContain('sess-f2');
    expect(closed).toContain('sess-f4');
  });

  it('loads long lists in portions but keeps pages beyond the visible portion', async () => {
    const w = mountMerge([makePdf('a', 'long.pdf', 200), makePdf('b', 'end.pdf', 2)]);
    await w.get('button[aria-label="Choose pages in long.pdf"]').trigger('click');
    await flushPromises();
    expect(w.findAll('.page-card').length).toBeLessThan(200);
    await w.get('input[aria-label="Include page 2 of long.pdf"]').trigger('change');
    expect(w.text()).toContain('Merged PDF: 201 pages');
    await w.get('form').trigger('submit');
    await flushPromises();
    const req = calls.find((c) => c.name === 'start')!.args?.request as JobRequest;
    expect(req.steps[0]).toMatchObject({
      items: [
        { input: 0, pages: '1,3-200' },
        { input: 1, pages: 'all' },
      ],
    });
    w.unmount();
  });

  it('prevents merging when all pages across all files are omitted and allows resetting', async () => {
    const files = [makePdf('a', 'a.pdf', 1), makePdf('b', 'b.pdf', 1)];
    const w = mountMerge(files);
    await flushPromises();

    await w.get('button[aria-label="Choose pages in a.pdf"]').trigger('click');
    await w.get('button[aria-label="Choose pages in b.pdf"]').trigger('click');
    await flushPromises();

    await w.get('input[aria-label="Include page 1 of a.pdf"]').trigger('change');
    await w.get('input[aria-label="Include page 1 of b.pdf"]').trigger('change');
    await flushPromises();

    const submit = w.get('button[type="submit"]');
    expect(submit.attributes('disabled')).toBeDefined();
    expect(w.text()).toContain('Keep at least one page to merge');

    // Resetting restores all pages and re-enables Merge.
    const reset = w.findAll('button').find((b) => b.text().trim() === 'Reset page choices');
    expect(reset).toBeDefined();
    await reset!.trigger('click');
    await flushPromises();

    expect(submit.attributes('disabled')).toBeUndefined();
    w.unmount();
  });
});
