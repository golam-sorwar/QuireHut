import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { settings } from '@/lib/store';
import { reviewAccess } from '@/lib/system-care/review';
import TrashReview from '@/components/system-care/cleanup/TrashReview.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
enableAutoUnmount(afterEach);
afterEach(() => {
  call.mockReset();
});
const context: SystemCareContext = {
  tabId: 'one',
  revision: 1,
  visible: true,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
const check = '[data-testid=sc-trash-check]';
const open = '[data-testid=sc-trash-open]';

describe('System trash review', () => {
  it('offers the Mac Trash without requesting a protected size check', async () => {
    const permissions = vi.fn();
    const previous = settings.careProtectedChoice;
    settings.careProtectedChoice = false;
    try {
      const panel = mount(TrashReview, {
        props: { context: { ...context, snapshot: { platform: 'macos' } as NonNullable<SystemCareContext['snapshot']> } },
        global: { provide: { [reviewAccess as symbol]: permissions } },
      });
      expect(panel.find(check).exists()).toBe(false);
      await panel.get('[data-testid=sc-trash-access]').trigger('click');
      expect(permissions).toHaveBeenCalledOnce();
      expect(call).not.toHaveBeenCalled();
    } finally {
      settings.careProtectedChoice = previous;
    }
  });
  it('distinguishes an empty bin from a missing reading and opens only the system view', async () => {
    call
      .mockResolvedValueOnce({
        volumes: [
          { label: 'Drive A', bytes: 0, items: 0, partial: false },
          { label: 'Drive B', bytes: null, items: null, partial: true },
        ],
      })
      .mockResolvedValueOnce(null);
    const panel = mount(TrashReview, { props: { context } });
    expect(call).not.toHaveBeenCalled();
    await panel.get(check).trigger('click');
    await flushPromises();
    expect(panel.findAll('li')[0]!.text()).toContain('0 items');
    expect(panel.findAll('li')[1]!.text()).toContain('Size not known');
    await panel.get(open).trigger('click');
    await flushPromises();
    expect(call.mock.calls).toEqual([['careTrash', { id: expect.any(String) }], ['careOpenTrash']]);
  });
  it('stops work on demand and drops late results after a refresh', async () => {
    const panel = mount(TrashReview, { props: { context } });
    for (const action of ['cancel', 'refresh']) {
      let finish!: (response: unknown) => void;
      call
        .mockReturnValueOnce(
          new Promise((resolve) => {
            finish = resolve;
          }),
        )
        .mockResolvedValueOnce(null);
      await panel.get(check).trigger('click');
      const id = call.mock.calls.at(-1)![1].id;
      if (action === 'cancel') await panel.get('[data-testid=sc-trash-cancel]').trigger('click');
      else await panel.setProps({ context: { ...context, revision: 2 } });
      expect(call).toHaveBeenLastCalledWith('cancelSystemCare', { id });
      finish({ volumes: [{ label: 'Old result', bytes: 8000, items: 1, partial: false }] });
      await flushPromises();
      expect(panel.text()).not.toContain('Old result');
    }
  });
  it('keeps partial readings clear and hides native errors', async () => {
    call
      .mockResolvedValueOnce({ volumes: [{ label: 'Home Trash', bytes: 123, items: 2, partial: true }] })
      .mockRejectedValueOnce(new Error('/private/user/'));
    const panel = mount(TrashReview, { props: { context } });
    await panel.get(check).trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('Partial reading');
    await panel.get(open).trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('file manager');
    expect(panel.text()).not.toContain('/private/user');
  });
});
