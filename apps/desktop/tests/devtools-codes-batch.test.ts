import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import CodesWorkspace from '@/components/devtools/CodesWorkspace.vue';
import { parseBatchInput } from '@/lib/devtools/codes';

const bridge = vi.hoisted(() =>
  vi.fn(async (name: string, _args: unknown): Promise<unknown> =>
    name === 'pickSave' ? { grant: 'save' } : { pages: 1, labels: 3 },
  ),
);
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: bridge }));

const mapping = { payload: 'ID', label: 'Title', copies: 'Qty' };

it('exports each reviewed row and copy in either ZIP format without passing filenames or captions', async () => {
  const w = mount(CodesWorkspace);
  try {
    await w.get('[data-testid="mode-tab-batch"]').trigger('click');
    await w.get('[aria-label="Batch code type"]').setValue('code39');
    bridge.mockResolvedValueOnce([{ handle: 'source', name: 'sample.csv' }]).mockResolvedValueOnce({
      text: 'payload,label,fileName,copies\n0001,Private,../same,2\n\nabc,A,X,1\n0001,B,../same,1',
    });
    await w
      .findAll('button')
      .find((b) => b.text() === 'Open CSV or JSON…')!
      .trigger('click');
    await flushPromises();
    for (const archive of ['svg', 'png']) {
      await w.get('[aria-label="Batch output"]').setValue(archive);
      const save = w.findAll('button').find((b) => b.text() === 'Export ZIP…')!;
      expect(save.attributes('disabled')).toBeDefined();
      expect(w.text()).toContain('Total images: 3');
      expect(w.get('table').text()).toContain(`row-0002-copy-001.${archive}`);
      expect(w.get('table').text()).toContain(`row-0005-copy-001.${archive}`);
      expect(w.get('table').text()).not.toContain('same');
      expect(w.find('.sheet-map').exists()).toBe(false);
      await w.get('.dt-alert-bar input[type="checkbox"]').setValue(true);
      bridge.mockResolvedValueOnce({ grant: 'save' }).mockResolvedValueOnce({ images: 3 });
      await save.trigger('click');
      await flushPromises();
      expect(bridge.mock.calls.at(-2)).toEqual(['pickSave', { name: 'Untitled.zip' }]);
      expect(bridge.mock.calls.at(-1)).toEqual([
        'runTool',
        {
          kind: 'devtools.code',
          params: {
            archive,
            symbology: 'code39',
            records: [
              { row: 2, payload: '0001', copies: 2 },
              { row: 5, payload: '0001', copies: 1 },
            ],
          },
          handles: ['source'],
          saveGrant: 'save',
        },
      ]);
      expect(w.get('[data-testid="devtools-status"]').text()).toContain(
        `Saved 3 ${archive.toUpperCase()} images in a ZIP. Excluded rows: 1.`,
      );
    }
  } finally {
    w.unmount();
  }
});

it('blocks truncated and oversized ZIPs, ignores PDF layout limits and respects a cancelled file picker', async () => {
  const w = mount(CodesWorkspace);
  try {
    await w.get('[data-testid="mode-tab-batch"]').trigger('click');
    await w.get('[aria-label="Batch output"]').setValue('png');
    await w.get('[aria-label="Batch code type"]').setValue('qr');
    const save = w.findAll('button').find((b) => b.text() === 'Export ZIP…')!;
    const records = w.get('[aria-label="Batch records"]');
    for (const input of ['0001\n'.repeat(501), 'payload,copies\n' + '0001,100\n'.repeat(51), 'payload,copies\n001,0']) {
      await records.setValue(input);
      expect(save.attributes('disabled')).toBeDefined();
    }
    await records.setValue('payload,copies\n' + '0001,100\n'.repeat(50));
    expect(save.attributes('disabled')).toBeUndefined();
    bridge.mockResolvedValueOnce(null);
    await save.trigger('click');
    await flushPromises();
    expect(bridge.mock.calls.at(-1)?.[0]).toBe('pickSave');
    expect(w.text()).toContain('Save cancelled.');
  } finally {
    w.unmount();
  }
});

it('keeps Code 39 IDs exact and rejects invalid JSON values instead of converting them', () => {
  const ids = [' 00A-Z .$/+% ', '00A-Z .$/+%', '0'.repeat(40), '0'.repeat(41), '*', 'abc', 'Å', 'A\t', ' '];
  const input = JSON.stringify(ids.map((ID) => ({ ID })));
  const result = parseBatchInput(input, 'code39', 500, { payload: 'ID', label: '', copies: '' });
  expect(result).toMatchObject({
    ok: true,
    summary: { totalLabels: 3, repeatedCount: 0, rows: ids.map((payload, i) => ({ payload, valid: i < 3 })) },
  });
});

it('sends only approved Code 39 rows to the sheet with mapped CSV whitespace and zeros intact', async () => {
  const w = mount(CodesWorkspace);
  try {
    await w.get('[data-testid="mode-tab-batch"]').trigger('click');
    await w.get('[aria-label="Batch code type"]').setValue('code39');
    await w.get('[aria-label="Batch records"]').setValue('\ufeffTitle,Qty,ID\r\nA,2, 001-X \r\nB,3,\t001-X\r\nC,1," 001-X "');
    await w.get('[aria-label="Map columns"]').setValue(true);
    for (const [key, column] of Object.entries(mapping)) await w.get(`[aria-label="${key} column"]`).setValue(column);
    const save = w.findAll('button').find((button) => button.text() === 'Export PDF…')!;
    expect(save.attributes('disabled')).toBeDefined();
    expect(w.get('table').text()).toContain('Code 39 accepts');
    expect(w.get('table').text()).toContain('Repeats row 2');
    await w.get('.dt-alert-bar input[type="checkbox"]').setValue(true);
    await save.trigger('click');
    await flushPromises();
    expect(bridge.mock.calls.at(-1)?.[1]).toMatchObject({
      kind: 'devtools.sheet',
      params: {
        symbology: 'code39',
        records: [
          { row: 2, payload: ' 001-X ', label: 'A', copies: 2 },
          { row: 4, payload: ' 001-X ', label: 'C', copies: 1 },
        ],
      },
    });
  } finally {
    w.unmount();
  }
});

it('identifies repeated encoded values by source row, not by label or number of copies', () => {
  const csv = '\ufeffTitle,Qty,ID\r\nA,0,0000000000000\r\n\r\n"A, ""B""",2,0000000000000\r\nC,1,000-0000000000';
  expect(parseBatchInput(csv, 'ean13', 500, mapping)).toMatchObject({
    ok: true,
    summary: {
      totalLabels: 3,
      repeatedCount: 1,
      invalidCount: 1,
      rows: [
        { row: 2, valid: false },
        { row: 4, payload: '0000000000000', label: 'A, "B"', copies: 2, repeatOf: null },
        { row: 5, payload: '0000000000000', copies: 1, repeatOf: 4 },
      ],
    },
  });
});

it('names the source line when broken CSV could shift the mapped values', () => {
  for (const bad of ['"bad,2,x', 'bad,2', 'bad,2,x,extra']) {
    expect(parseBatchInput(`Title,Qty,ID\nA,1,x\n\n${bad}`, 'qr', 500, mapping)).toMatchObject({
      ok: false,
      error: expect.stringMatching(/row 4/i),
    });
  }
});

it('requires a choice between JSON value fields and keeps the exact spelling of each accepted ID', () => {
  const input = '[{"code":"wrong","value":"009007199254740993"},{"value":-0},{"value":9007199254740991}]';
  expect(parseBatchInput(input, 'qr')).toMatchObject({ ok: false, error: expect.stringContaining('Map columns') });
  const choice = { payload: 'value', label: '', copies: '' };
  expect(parseBatchInput(input, 'qr', 500, choice)).toMatchObject({
    ok: true,
    summary: { rows: [{ payload: '009007199254740993' }, { payload: '-0' }, { payload: '9007199254740991' }] },
  });
  for (const number of ['9007199254740993', '1.0000000000000001', '1e2']) {
    expect(parseBatchInput(`[{"value":${number}}]`, 'qr', 500, choice)).toMatchObject({
      ok: false,
      error: expect.stringContaining('row 1'),
    });
  }
});

it('does not turn negative numbers into valid positive EANs or replace incomplete Unicode in IDs', () => {
  expect(parseBatchInput('[{"code":-4006381333931},{"code":"4006381333931"}]', 'ean13')).toMatchObject({
    ok: true,
    summary: { rows: [{ valid: false }, { valid: true }], totalLabels: 1 },
  });
  expect(parseBatchInput('[{"value":"\\ud83d"},{"value":"\\ud83d\\udce6"}]', 'qr')).toMatchObject({
    ok: true,
    summary: { rows: [{ valid: false }, { valid: true, payload: '📦' }], totalLabels: 1 },
  });
});

it('previews invalid JSON fields alongside exact IDs, repeats and intentional copies before export', async () => {
  const w = mount(CodesWorkspace);
  try {
    await w.get('[data-testid="mode-tab-batch"]').trigger('click');
    await w.get('[aria-label="Batch code type"]').setValue('qr');
    await w.get('[aria-label="Batch records"]').setValue(
      JSON.stringify([
        { ID: '0009007199254740993', Title: 'Pack', Qty: 2 },
        { ID: 'bad', Title: { text: 'Nested' }, Qty: 1 },
        { Title: 'Missing', Qty: 1 },
        { Qty: 1, Title: 'Box', ID: '0009007199254740993', Other: 'X' },
      ]),
    );
    await w.get('[aria-label="Map columns"]').setValue(true);
    for (const [key, column] of Object.entries(mapping)) await w.get(`[aria-label="${key} column"]`).setValue(column);
    const save = w.findAll('button').find((button) => button.text() === 'Export PDF…')!;
    expect(save.attributes('disabled')).toBeDefined();
    expect(w.get('table').text()).toContain('Use text for the label');
    expect(w.get('table').text()).toContain('Repeats row 1');
    expect(w.text()).toContain('Repeated values: 1');
    expect(w.findAll('.sheet-map .filled').map((cell) => cell.text())).toEqual(['1', '1', '4']);
    const skip = w.get('.dt-alert-bar input[type="checkbox"]');
    await skip.setValue(true);
    await w.get('[aria-label="label column"]').setValue('Other');
    expect(save.attributes('disabled')).toBeDefined();
    await w.get('[aria-label="label column"]').setValue('Title');
    await skip.setValue(true);
    await save.trigger('click');
    await flushPromises();
    expect(bridge.mock.calls.at(-1)?.[1]).toMatchObject({
      kind: 'devtools.sheet',
      params: {
        records: [
          { row: 1, payload: '0009007199254740993', label: 'Pack', copies: 2 },
          { row: 4, payload: '0009007199254740993', label: 'Box', copies: 1 },
        ],
      },
    });
  } finally {
    w.unmount();
  }
});
