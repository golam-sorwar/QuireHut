import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import type { CarePhones } from '@/bindings/CarePhones';
import PhoneFiles from '@/components/system-care/storage/PhoneFiles.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
beforeEach(() => void call.mockReset().mockResolvedValue(null));

const phones = (status: string, keep: boolean[]): CarePhones => ({
  backups: { status, rows: keep.map((k, i) => ({ name: 'Phone ' + i, bytes: 2e9, partial: i === 1, keep: k })) },
  support: { status: 'Missing', rows: [] },
});

it('names the newest backup of a device and never offers to remove one', async () => {
  call.mockResolvedValueOnce(phones('Checked', [true, false]));
  const w = mount(PhoneFiles, { props: { kind: 'backups', enabled: true, mac: true } });
  expect(call).not.toHaveBeenCalled();
  await w.get('[data-testid=sc-phones-check]').trigger('click');
  await flushPromises();
  const rows = w.findAll('li').map((row) => row.text());
  expect(rows[0]).toContain('Keep');
  expect(rows[1]).toContain('A newer one exists for this device');
  expect(rows[1]).toContain('At least');
  expect(w.findAll('button')).toHaveLength(1);
  expect(call.mock.calls.map(([name]) => name)).toEqual(['carePhones']);
});

it('says why a place could not be read and ignores an answer that comes after Stop', async () => {
  call.mockResolvedValueOnce(phones('Permission needed', []));
  const w = mount(PhoneFiles, { props: { kind: 'backups', enabled: true, mac: true } });
  await w.get('[data-testid=sc-phones-check]').trigger('click');
  await flushPromises();
  expect(w.text()).toContain('Permissions');
  expect(w.text()).not.toContain('None found');

  let answer!: (value: CarePhones) => void;
  call.mockReturnValueOnce(new Promise((done) => (answer = done)));
  await w.get('[data-testid=sc-phones-check]').trigger('click');
  const id = call.mock.calls.at(-1)![1].id;
  await w.get('[data-testid=sc-phones-stop]').trigger('click');
  expect(call).toHaveBeenLastCalledWith('cancelSystemCare', { id });
  answer(phones('Checked', [true]));
  await flushPromises();
  expect(w.findAll('li')).toHaveLength(0);
  expect(w.text()).toContain('Stopped');
});
