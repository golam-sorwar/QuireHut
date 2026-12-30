import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { NotebookAsk } from '@/bindings/NotebookAsk';
import type { NoteFile } from '@/bindings/NoteFile';
import * as bridge from '@/lib/bridge';
import { comparisonNote } from '@/lib/comparisonNote';
import type { DataTable, ReconcileReport } from '@/lib/data';
import { literalNote } from '@/lib/sendTo';
import { goBack, returns } from '@/lib/sendTo/route';
import { activeId, tabs } from '@/lib/store';
import DataStudio from '@/views/DataStudio.vue';
import compared from './fixtures/data-review-compared.json';

afterEach(async () => {
  await flushPromises();
  vi.restoreAllMocks();
  tabs.splice(1);
  activeId.value = 'home';
  returns.clear();
});
enableAutoUnmount(afterEach);

function ledger(): ReconcileReport {
  const report = structuredClone(compared) as ReconcileReport;
  const amount = report.entries[2]!;
  amount.keyValues = ['0003'];
  Object.assign(amount.diffs[0]!, {
    leftColumn: 'Amount',
    rightColumn: 'Amount',
    leftValue: '125.01',
    rightValue: '126.01',
    delta: '1.00',
  });
  const currency = structuredClone(amount);
  currency.id = 'entry-000009';
  currency.keyValues = ['0006'];
  currency.leftRows[0]!.sourceRow = 7;
  currency.rightRows[0]!.sourceRow = 9;
  Object.assign(currency.diffs[0]!, {
    leftColumn: 'Currency',
    rightColumn: 'Currency',
    leftValue: 'EUR',
    rightValue: 'USD',
    delta: null,
  });
  report.entries.push(currency);
  report.summary.changed = 2;
  return report;
}

async function review(report = ledger(), source: Partial<DataTable> = {}) {
  const table: DataTable = {
    sourceName: 'Ledger.csv',
    sourceKind: 'csv',
    sheetName: null,
    availableSheets: [],
    delimiter: ',',
    encoding: 'utf-8',
    dateConvention: 'ymd',
    headers: ['ID', 'Amount', 'Currency'],
    columns: [],
    rows: [],
    warnings: [],
  };
  tabs.push({ id: 'ledger', kind: 'tool', title: table.sourceName, tool: 'data-studio', files: [] });
  activeId.value = 'ledger';
  const saved: NoteFile[] = [];
  vi.spyOn(bridge, 'call').mockImplementation(async (name, args) => {
    if (name === 'runTool') return report as never;
    if (name === 'keepReview') return true as never;
    if (name !== 'notebook') return null as never;
    const { ask } = args as { ask: NotebookAsk };
    if (ask.act === 'list') return { notes: [], deleted: [] } as never;
    if (ask.act === 'save') {
      saved.push(ask.note);
      return { ...ask.note, id: 'exceptions', revision: 'r' } as never;
    }
    throw Error();
  });
  const w = mount(DataStudio, {
    props: { initialLeft: { ...table, ...source }, initialRight: { ...table, sourceName: 'Register.csv' } },
    global: { stubs: { teleport: true } },
  });
  const click = async (label: string) => {
    await w
      .findAll('button')
      .find((b) => b.text().startsWith(label))!
      .trigger('click');
    await flushPromises();
  };
  await click('2. Match columns');
  await click('Compare tables');
  if (!('page' in report)) await click('Changed (');
  const details = () => w.get('[aria-label="What to send"]').setValue('exceptions');
  const send = async () => {
    await click('Send to');
    await click('Notes & Reminders');
    expect(saved).toHaveLength(0);
    await w.get('form.attach').trigger('submit');
    await flushPromises();
    expect(saved).toHaveLength(1);
    return saved[0]!.text;
  };
  return { w, details, send, click, saved };
}

it('sends the reviewed Changed exceptions with identifiers and both source rows and returns to the same review', async () => {
  const { w, details, send } = await review();
  await details();
  const preview = w.get('[aria-label="Exception preview"]').element.textContent!;
  expect(preview).toContain('First: Ledger.csv → Second: Register.csv');
  expect(preview).toContain('First row 4 / Second row 4 · Identifier: "0003" · "Amount": "125.01" → "126.01" (delta 1.00)');
  expect(preview).toContain('First row 7 / Second row 9 · Identifier: "0006" · "Currency": "EUR" → "USD"');
  expect(preview).toContain('Use Back while the comparison is open');
  expect(preview).not.toMatch(/DUP|ONLY|000123|2025-03-01/);
  expect(await send()).toBe(literalNote(preview));
  expect(tabs.at(-1)).toMatchObject({ tool: 'notes' });
  goBack();
  expect(activeId.value).toBe('ledger');
  expect(w.get('[aria-pressed="true"]').text()).toContain('Changed');
});

it('keeps summary only as the default even after filtering', async () => {
  const { send } = await review();
  const text = await send();
  expect(text).toContain('Changed 2');
  expect(text).not.toMatch(/0003|0006|125\.01/);
});

it('drops a pending transfer on a filter change and escapes only the newly reviewed text', async () => {
  const report = ledger();
  report.entries[2]!.diffs[0]!.rightValue = '[[note]]\n- [ ] task <img>';
  const { w, click, details, send, saved } = await review(report);
  await details();
  await click('Send to');
  await click('Notes & Reminders');
  await w.get('[aria-label="Filter entries"]').setValue('0003');
  expect(w.find('form.attach').exists()).toBe(false);
  expect(saved).toHaveLength(0);
  await details();
  const text = await send();
  expect(text).toContain('0003');
  expect(text).toContain('\\[\\[note\\]\\]');
  expect(text).not.toMatch(/0006|USD|<img>|\n- \[ \]/);
});

it('sends only locations and status when workbook visibility is unknown', async () => {
  const report = ledger();
  report.entries[2]!.leftRows[0]!.sheet = 'Payments';
  const { details, send } = await review(report, { sourceKind: 'xlsx', sourceName: 'Ledger.xlsx' });
  await details();
  const text = await send();
  expect(text).toContain('Cell values and identifiers are omitted');
  expect(text).toContain('Changed · First row 4 (Payments)');
  expect(text).not.toMatch(/0003|0006|125\.01|USD/);
});

it('refuses exception details for a credential column but keeps the summary available', async () => {
  const { w, details, send } = await review(ledger(), { headers: ['ID', 'API key'] });
  await details();
  expect(w.text()).toContain('may contain credentials');
  expect(w.find('[aria-label="Send to"]').exists()).toBe(false);
  await w.get('[aria-label="What to send"]').setValue('summary');
  expect(await send()).not.toMatch(/API key|0003|0006/);
});

it('keeps repeated identifiers grouped, without unrelated rows, comments or proposed pairings', async () => {
  const report = ledger();
  const duplicate = report.entries[3]!;
  duplicate.decision = { entryId: duplicate.id, action: 'ignore', note: 'Private comments' };
  const { w, details, send, click } = await review(report);
  await click('Needs your decision (');
  await w.get('[aria-label="Filter entries"]').setValue('left row 5');
  await details();
  const text = await send();
  expect(text).toContain('Needs your decision · First row 5, First row 6 / Second row 5');
  expect(text).toContain('Ignored');
  expect(text).toContain('DUP');
  expect(text).not.toMatch(/Private comments|5\.00|TWO|IGN/);
});

it('never presents one page as all exceptions', async () => {
  const report = { ...ledger(), page: { index: 0, count: 2, start: 0, total: 18 } };
  const { w, details } = await review(report);
  await details();
  expect(w.text()).toContain('Save the CSV exceptions to include all pages');
  expect(w.find('[aria-label="Send to"]').exists()).toBe(false);
});

it('rejects oversized or sensitive exceptions in full, including large groups and multi-byte text', () => {
  const entry = ledger().entries[2]!;
  const names = { left: 'Ledger.csv', right: 'Register.csv' };
  expect(comparisonNote(Array(100).fill(entry), names, false)).toHaveProperty('text');
  expect(comparisonNote(Array(101).fill(entry), names, false)).toHaveProperty('problem');
  expect(comparisonNote([{ ...entry, leftRows: Array(1001).fill(entry.leftRows[0]) }], names, false)).toHaveProperty('problem');
  for (const key of ['한'.repeat(45_000), 'Bearer confidential']) {
    expect(comparisonNote([entry, { ...entry, keyValues: [key] }], names, false)).toHaveProperty('problem');
  }
  expect(comparisonNote([{ ...entry, status: 'matched' }], names, false)).toHaveProperty('problem');
});
