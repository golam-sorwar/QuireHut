import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { OutputFile } from '@/bindings/OutputFile';
import type { SizeReport } from '@/bindings/SizeReport';
import { largestChangePage, sourceOfOutput } from '@/lib/size';

let refuseDraft = false;
const calls: { name: string; args?: Record<string, unknown> }[] = [];
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: vi.fn(async (name: string, args?: Record<string, unknown>) => {
    calls.push({ name, args });
    if (name === 'useOutput') {
      return { handle: 'after-file', name: 'compressed.pdf', bytes: 420_000, revision: '2', info: null, error: null };
    }
    if (name === 'open') {
      const h = String(args?.handle ?? '');
      if (refuseDraft && h === 'after-file') throw new Error('unreadable');
      return {
        session: `sess-${h}`,
        name: h === 'after-file' ? 'compressed.pdf' : 'original.pdf',
        bytes: h === 'after-file' ? 420_000 : 1_200_000,
        version: 1,
        dirty: false,
        samePages: true,
        warnings: [],
        undo: null,
        redo: null,
        info: {
          type: 'pdf',
          pages: [
            { width: 595, height: 842, rotation: 0, label: '1' },
            { width: 595, height: 842, rotation: 0, label: '2' },
            { width: 595, height: 842, rotation: 0, label: '3' },
          ],
        },
      };
    }
    return null;
  }),
  draw: vi.fn(async () => ({ width: 10, height: 10, full: [10, 10], warnings: [], data: new Uint8ClampedArray(400) })),
}));

import PdfBeforeAfter from '@/components/PdfBeforeAfter.vue';

describe('ED-1 Compress PDF before and after preview', () => {
  beforeEach(() => {
    calls.length = 0;
  });

  it('picks the page with the largest expected byte reduction', () => {
    const report: SizeReport = {
      total: 1_200_000,
      pages: 4,
      shares: [],
      repeated: 0,
      losses: {
        textPages: 0,
        links: 0,
        fields: 0,
        bookmarks: 0,
        comments: 0,
        attachments: 0,
        layers: 0,
        tagged: false,
        signed: false,
      },
      items: [
        {
          kind: 'photo',
          name: 'Thumb',
          bytes: 100_000,
          pages: [0],
          shared: 1,
          width: 400,
          height: 300,
          dpi: 150,
          reason: 'shrinks',
          after: 80_000,
        },
        {
          kind: 'photo',
          name: 'Hero photo',
          bytes: 900_000,
          pages: [2],
          shared: 1,
          width: 3000,
          height: 2000,
          dpi: 300,
          reason: 'shrinks',
          after: 150_000,
        },
      ],
    };
    expect(largestChangePage(report)).toBe(2);
    expect(largestChangePage(undefined)).toBe(0);
  });

  it('pairs a compressed PDF with its own input after an earlier file fails', () => {
    const items = [{ outputs: [] }, { outputs: [{ handle: 'out' }] }];
    expect(sourceOfOutput(items, 'out')).toBe(1);
    expect(sourceOfOutput(items, 'missing')).toBe(-1);
  });

  it('closes the original when the compressed preview fails to open', async () => {
    refuseDraft = true;
    try {
      const w = mount(PdfBeforeAfter, {
        props: {
          before: { handle: 'orig', bytes: 42 } as OpenedFile,
          after: { handle: 'draft', facts: { bytes: 34 } } as OutputFile,
        },
      });
      await flushPromises();
      expect(w.get('[role="alert"]').text()).toContain('Could not open');
      expect(calls.filter((c) => c.name === 'close').map((c) => c.args?.session)).toEqual(['sess-orig']);
      expect(calls.find((c) => c.name === 'forget')?.args?.handles).toEqual(['after-file']);
      w.unmount();
    } finally {
      refuseDraft = false;
    }
  });

  it('opens at the largest-change page, zooms to 200%, switches modes, and releases sessions on unmount', async () => {
    const before = {
      handle: 'orig',
      name: 'brochure.pdf',
      bytes: 1_200_000,
      revision: '1',
      info: null,
      error: null,
    } as OpenedFile;
    const after: OutputFile = {
      handle: 'draft-1',
      name: 'brochure.pdf',
      saved: false,
      facts: {
        bytes: 420_000,
        pages: 3,
        width: null,
        height: null,
        warnings: [],
        quality: null,
        unchanged: false,
      },
    };
    const w = mount(PdfBeforeAfter, {
      props: { before, after, initialPage: 2 },
      global: {
        stubs: {
          TileSurface: { template: '<div class="tile-stub" :data-page="page" :data-zoom="zoom" />', props: ['page', 'zoom'] },
        },
      },
    });
    await flushPromises();

    expect(w.text()).toContain('Page 3 of 3');
    expect(w.text()).toContain('Page with the largest change');

    const zoom200 = w.findAll('button').find((b) => b.text().trim() === '200%');
    expect(zoom200).toBeDefined();
    await zoom200!.trigger('click');
    await flushPromises();
    expect(zoom200!.attributes('aria-pressed')).toBe('true');

    // Keyboard arrow adjusts the divider slider.
    const slider = w.get('[role="slider"]');
    expect(slider.attributes('aria-valuenow')).toBe('50');
    await slider.trigger('keydown', { key: 'ArrowRight' });
    expect(slider.attributes('aria-valuenow')).toBe('52');

    // Switch to Side by side mode.
    const beside = w.findAll('button[role="radio"]').find((b) => b.text().includes('Side by side'));
    expect(beside).toBeDefined();
    await beside!.trigger('click');
    await flushPromises();
    expect(w.find('.views.two').exists()).toBe(true);

    // Unmount closes both temporary viewer sessions.
    w.unmount();
    await flushPromises();
    const closed = calls.filter((c) => c.name === 'close').map((c) => c.args?.session);
    expect(closed).toContain('sess-orig');
    expect(closed).toContain('sess-after-file');
  });
});
