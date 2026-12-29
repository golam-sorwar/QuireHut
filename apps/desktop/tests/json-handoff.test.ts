import { mount, flushPromises } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { defaults, parse } from '@/lib/studio/document';
import { table } from '@/lib/studio/transform';
import Grid from '@/components/studio/Grid.vue';
const { call } = vi.hoisted(() => ({ call: vi.fn() }));
import { openReviewedTable } from '@/lib/store';

vi.mock('@/lib/bridge', () => ({ call }));
vi.mock('@/lib/store', async (real) => ({ ...(await real<typeof import('@/lib/store')>()), openReviewedTable: vi.fn() }));

afterEach(() => vi.resetAllMocks());

const source =
  '[{"code":"00123","id":12345678901234567890,"email":"original@example.test","total":1.00},{"code":"987","id":1e300,"email":"b@example.test","total":-0}]';
function render() {
  const data = table(parse(source).root, defaults);
  const w = mount(Grid, { props: { data, options: defaults } });
  const click = async (label: string) => {
    const button = w.findAll('button').find((b) => b.text() === label);
    expect(button, label).toBeDefined();
    await button!.trigger('click');
    await flushPromises();
  };
  return { w, click, data };
}
it('passes only the visible columns and filtered rows without a floating point conversion', async () => {
  const { w, click } = render();
  await w.get('input[type="search"]').setValue('00123');
  const selector = w.get('select');
  (selector.element as HTMLSelectElement).selectedIndex = 3;
  await selector.trigger('change');
  await click('Open in Spreadsheet Studio');
  const result = vi.mocked(openReviewedTable).mock.calls[0]![0];
  expect(result.headers).toEqual(['code', 'id', 'total']);
  expect(result.rows).toEqual([{ sourceRow: 1, cells: ['00123', '12345678901234567890', '1.00'] }]);
  expect(result.columns[0]?.hasLeadingZeros).toBe(true);
  expect(result.columns[1]?.hasLongDigits).toBe(true);
  expect(call).not.toHaveBeenCalled();
  w.unmount();
});
it('shows only made-up rows, keeps the source available and waits for an explicit local sample request', async () => {
  const { w, click, data } = render();
  await click('Create sample data');
  expect(w.findAll('tbody tr')).toHaveLength(5);
  expect(w.text()).not.toContain('original@example.test');
  expect(w.text()).toContain('sample1@example.test');
  expect(call).not.toHaveBeenCalled();
  call.mockResolvedValueOnce({
    projects: [
      { project: { name: 'First', id: 'a' }, status: { smtpRunning: false } },
      { project: { name: 'Second', id: 'b' }, status: { smtpRunning: true } },
    ],
  });
  await click('Email Sandbox');
  expect(call).toHaveBeenCalledTimes(1);
  expect(w.text()).not.toContain('First');
  expect(w.text()).toContain('Second');
  call.mockResolvedValueOnce({ accepted: true, message: 'Accepted' });
  await click('Send sample email');
  expect(call).toHaveBeenCalledWith('mailSendSample', { project: 'b', to: 'sample1@example.test' });
  expect(call).toHaveBeenCalledTimes(2);
  await click('Show original data');
  expect(w.findAll('tbody tr')).toHaveLength(2);
  expect(w.text()).toContain('original@example.test');
  expect(data).toEqual(table(parse(source).root, defaults));
  w.unmount();
});
it('offers no send action for a stopped mailbox', async () => {
  const { w, click } = render();
  call.mockResolvedValueOnce({ projects: [] });
  await click('Create sample data');
  await click('Email Sandbox');
  expect(w.text()).toContain('Start SMTP');
  expect(w.text()).not.toContain('Send sample email');
  expect(call).toHaveBeenCalledTimes(1);
  w.unmount();
});
