import { flushPromises, mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import CodesWorkspace from '@/components/devtools/CodesWorkspace.vue';
import DiagnosticsWorkspace from '@/components/devtools/DiagnosticsWorkspace.vue';
import { parseBatchInput } from '@/lib/devtools/codes';

const bridge = vi.hoisted(() =>
  vi.fn(async (name: string, _args: unknown) => (name === 'pickSave' ? { grant: 'test-save' } : { pages: 1, labels: 2 })),
);
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: bridge }));

const capture = JSON.stringify({
  log: {
    entries: [
      {
        startedDateTime: '2026-01-01T01:00:00.050+01:00',
        time: 50,
        timings: { dns: -1, connect: 20, ssl: 10, wait: 30, PRIVATE_NOTE: 25 },
        request: {
          method: 'GET',
          url: '/PRIVATE_PATH?token=PRIVATE_VALUE',
          headers: [{ name: 'X-Note', value: 'PRIVATE_NOTE' }],
        },
        response: { status: 200, content: { text: 'PRIVATE_BODY' } },
      },
      { startedDateTime: '2026-01-01T00:00:00Z', time: 80, response: { status: 404 } },
      { startedDateTime: 'not a date', time: 10 },
    ],
  },
});

describe('Local HAR timing', () => {
  it('anchors requests to the first start across filters and does not add TLS twice', async () => {
    const w = mount(DiagnosticsWorkspace, { props: { activeMode: 'har' } });
    try {
      await w.get('#u06-har').setValue(capture);
      expect(w.findAll('.click-row')[2]!.text()).toContain('Start unknown');
      await w.get('[aria-label="Find requests"]').setValue('200');
      const bar = w.get('.wf-bar');
      expect(bar.attributes('aria-label')).toContain('+50 ms');
      expect(bar.get('.wf-request').attributes('style')).toContain('margin-left: 50%');
      expect(bar.findAll('.wf-phase')).toHaveLength(2);
      expect(bar.get('.wf-phase').attributes('style')).toContain('width: 40%');
    } finally {
      w.unmount();
    }
  });

  it('copies only timing data when selected, including after revealing bodies and secrets', async () => {
    const copy = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue();
    const w = mount(DiagnosticsWorkspace, { props: { activeMode: 'har' } });
    try {
      await w.get('#u06-har').setValue(capture);
      await w.get('[data-testid="har-reveal-secrets"]').setValue(true);
      await w.get('[data-testid="har-reveal-bodies"]').setValue(true);
      await w.get('[aria-label="Export timings only"]').setValue(true);
      await w.get('[data-testid="copy-output-btn"]').trigger('click');
      const report = copy.mock.calls.at(-1)![0];
      expect(report).not.toMatch(/PRIVATE|2026|Headers|Body|url/);
      const entries = JSON.parse(report);
      expect(entries[0]).toEqual({
        request: 1,
        status: 200,
        startMs: 50,
        timeMs: 50,
        timings: { connect: 20, ssl: 10, wait: 30 },
      });
      expect(entries[2].startMs).toBeNull();
      await w.get('[data-testid="save-output-btn"]').trigger('click');
      await flushPromises();
      expect(bridge.mock.calls.at(-1)?.[1]).toMatchObject({ kind: 'devtools.save', params: { content: report } });
    } finally {
      copy.mockRestore();
      w.unmount();
    }
  });
});

const mapping = { payload: 'SKU', label: 'Item', copies: 'Qty' };
describe('Mapped label sheets', () => {
  it('keeps quoted CSV fields and source numbers and flags bad repeats', () => {
    const result = parseBatchInput('Qty,SKU,Item\n\n2,0012,"A, B"\n1e1,0003,C', 'qr', 500, mapping);
    expect(result).toMatchObject({
      ok: true,
      summary: {
        totalLabels: 2,
        rows: [
          { row: 3, payload: '0012', label: 'A, B', copies: 2 },
          { row: 4, valid: false },
        ],
      },
    });
    expect(parseBatchInput('Qty,SKU,Item\n2,0012', 'qr', 500, mapping).ok).toBe(false);
    expect(parseBatchInput('Qty,SKU,Item' + ',X'.repeat(126), 'qr', 500, mapping).ok).toBe(false);
    expect(parseBatchInput('Qty,SKU,Item\n' + '1,0001,Box\n'.repeat(501), 'qr', 500, mapping)).toMatchObject({
      ok: true,
      truncated: true,
      summary: { validCount: 500 },
    });
  });

  it('maps JSON by key, keeps quoted IDs, and rejects rounded numbers and ambiguous records', () => {
    const valid = parseBatchInput('[{"Item":"Kit","Qty":3,"SKU":"009007199254740993"},{"Item":"Missing"}]', 'qr', 500, mapping);
    expect(valid).toMatchObject({
      ok: true,
      summary: { totalLabels: 3, rows: [{ payload: '009007199254740993', label: 'Kit' }, { valid: false }] },
    });
    for (const raw of [
      '[{"SKU":9007199254740993}]',
      '[{"SKU":1.00000000000000001}]',
      '[{"SKU":"x","SKU":"y"}]',
      'SKU,SKU\na,b',
    ]) {
      expect(parseBatchInput(raw, 'qr', 500, { payload: 'SKU', label: '', copies: '' }).ok).toBe(false);
    }
  });

  it('previews mapped repeats and blocks export if a chosen column disappears', async () => {
    const w = mount(CodesWorkspace);
    try {
      await w.get('[data-testid="mode-tab-batch"]').trigger('click');
      await w.get('[aria-label="Batch code type"]').setValue('qr');
      await w.get('[aria-label="Batch records"]').setValue('Qty,SKU,Item\n2,0012,Box');
      await w.get('[aria-label="Map columns"]').setValue(true);
      for (const [name, value] of Object.entries(mapping)) await w.get(`[aria-label="${name} column"]`).setValue(value);
      expect(w.get('table').text()).toContain('0012');
      expect(w.get('table').text()).toContain('Box');
      expect(w.findAll('.sheet-map .filled')).toHaveLength(2);
      await w
        .findAll('button')
        .find((b) => b.text() === 'Export PDF…')!
        .trigger('click');
      await flushPromises();
      expect(bridge.mock.calls.at(-1)?.[1]).toMatchObject({
        kind: 'devtools.sheet',
        params: { records: [{ row: 2, payload: '0012', label: 'Box', copies: 2 }] },
      });
      await w.get('[aria-label="Batch records"]').setValue('Qty,Other,Item\n2,0012,Box');
      expect(w.get('[role="alert"]').text()).toContain('column');
      expect(
        w
          .findAll('button')
          .find((b) => b.text() === 'Export PDF…')!
          .attributes('disabled'),
      ).toBeDefined();
    } finally {
      w.unmount();
    }
  });
});
