import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import ShareInspection from '@/components/system-care/privacy/ShareInspection.vue';
import AccessReview from '@/components/system-care/privacy/AccessReview.vue';
import SiteReview from '@/components/system-care/privacy/SiteReview.vue';
import { compareReviews, inspectCopy, pdfReview, photoReview } from '@/lib/system-care/privacy/sharing';
import type { SystemCareContext } from '@/lib/system-care/contract';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
afterEach(() => {
  call.mockReset();
});
const context: SystemCareContext = {
  tabId: 'one',
  visible: true,
  revision: 1,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
const file = { handle: 'private-file', revision: 'one', name: 'private-name.pdf', bytes: 100, info: null, error: null };
const details = [{ part: 'comments' as const, count: 2, examples: ['private-name'], pages: [1], removable: true }];

describe('Compare before sharing', () => {
  it('keeps only the type and counts of reported details', () => {
    const photo = photoReview({ taken: 'private-time', metadata: ['private-make'], hasGps: true });
    const pdf = pdfReview(details, true);
    expect(JSON.stringify({ pdf, photo })).not.toContain('private-');
    expect(photo.signals.map((entry) => entry.count)).toEqual([1, 1, 1]);
    expect(compareReviews(photo, pdf)).toBeNull();
    expect(compareReviews(pdf, pdfReview([], false))).toEqual([{ title: 'Comments and drawings', before: 2, after: 0 }]);
  });
  it('checks a PDF only after consent and releases both picker handles after comparing copies', async () => {
    for (const [handle, items] of [
      ['one', details],
      ['two', []],
    ] as const) {
      call
        .mockResolvedValueOnce([{ ...file, handle }])
        .mockResolvedValueOnce({ ...file, handle, info: { type: 'pdf', signed: handle === 'one' } })
        .mockResolvedValueOnce(items)
        .mockResolvedValueOnce(null);
    }
    const panel = mount(ShareInspection, { props: { context } });
    expect(call).not.toHaveBeenCalled();
    for (const handle of ['one', 'two']) {
      await panel.get('[data-testid=sc-share-pick]').trigger('click');
      await flushPromises();
      expect(panel.html()).not.toContain('private-');
      expect(panel.text()).toContain('Comments and drawings');
      expect(panel.text()).toContain('signed original');
      expect(call).toHaveBeenLastCalledWith('forget', { handles: [handle] });
    }
    expect(panel.findAll('tbody td').map((cell) => cell.text())).toEqual(['2', '0']);
    expect(call.mock.calls.map((args) => args[0])).toEqual([
      'pickFiles',
      'inspect',
      'hidden',
      'forget',
      'pickFiles',
      'inspect',
      'hidden',
      'forget',
    ]);
    await panel.setProps({ context: { ...context, visible: false } });
    expect(panel.text()).not.toContain('signed original');
    panel.unmount();
  });
  it('reports location data without printing photo metadata or opening the PDF reader', async () => {
    call
      .mockResolvedValueOnce([file])
      .mockResolvedValueOnce({ ...file, info: { type: 'image', metadata: ['private-tag'], hasGps: true } })
      .mockResolvedValueOnce(null);
    const result = await inspectCopy(() => true);
    expect(result?.signals[0]?.title).toBe('Location data');
    expect(JSON.stringify(result)).not.toContain('private-');
    expect(call.mock.calls.map((args) => args[0])).toEqual(['pickFiles', 'inspect', 'forget']);
  });
  it('releases the new handle on failure and keeps the original data out of errors', async () => {
    call.mockResolvedValueOnce([file]).mockRejectedValueOnce(new Error('private-error')).mockResolvedValueOnce(null);
    const panel = mount(ShareInspection, { props: { context } });
    await panel.get('[data-testid=sc-share-pick]').trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('Couldn’t check');
    expect(panel.html()).not.toContain('private-');
    expect(call).toHaveBeenLastCalledWith('forget', { handles: [file.handle] });
    panel.unmount();
  });
  it('drops a late picker result without reading it and rejects changed identity', async () => {
    call.mockResolvedValueOnce([file]).mockResolvedValueOnce(null);
    expect(await inspectCopy(() => false)).toBeNull();
    expect(call.mock.calls.map((args) => args[0])).toEqual(['pickFiles', 'forget']);
    call
      .mockResolvedValueOnce([file])
      .mockResolvedValueOnce({ ...file, revision: 'changed', info: { type: 'pdf' } })
      .mockResolvedValueOnce(null);
    await expect(inspectCopy(() => true)).rejects.toThrow('Unavailable input');
    expect(call).toHaveBeenLastCalledWith('forget', { handles: [file.handle] });
    expect(call.mock.calls.some((args) => args[0] === 'hidden')).toBe(false);
  });
});

describe('Profile and permission checks', () => {
  it('compares controls only after choosing the scope and can protect a sign-in', async () => {
    const panel = mount(SiteReview);
    const select = (key: string) => panel.get('[data-testid=sc-privacy-' + key + ']');
    expect(panel.find('[data-testid=sc-privacy-hosts]').exists()).toBe(false);
    const fields = { browser: 'Edge', profile: 'work', container: 'none', location: 'tab', problem: 'cookies', period: 'all' };
    for (const [key, value] of Object.entries(fields)) await select(key).setValue(value);
    expect(panel.text()).toContain('work policies');
    await select('hosts').setValue('one');
    await panel.get('[data-testid=sc-site-keep]').setValue(true);
    expect(panel.text()).toContain('Keep this sign-in');
    expect((select('hosts').element as HTMLSelectElement).value).toBe('');
    await select('browser').setValue('Safari');
    expect(panel.text()).toContain('iCloud');
    expect(call).not.toHaveBeenCalled();
    panel.unmount();
  });
  it.each([
    ['windows', 'Desktop apps'],
    ['macos', 'System Settings'],
    ['linux', 'Flatpak'],
  ])('explains %s access separately from recent use', async (platform, owner) => {
    const panel = mount(AccessReview, { props: { platform } });
    expect(panel.text()).toContain(owner);
    await panel.get('[data-testid=sc-access-scope]').setValue('broad');
    expect(panel.text()).toContain('selected item or site');
    await panel.get('[data-testid=sc-access-use]').setValue('unexpected');
    expect(panel.text()).toContain('Confirm which app is active');
    await panel.get('[aria-label="Permission to review"]').setValue('extensions');
    expect(panel.get<HTMLSelectElement>('[data-testid=sc-access-use]').element.value).toBe('');
    expect(call).not.toHaveBeenCalled();
    panel.unmount();
  });
});
