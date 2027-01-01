import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import RemovalReview from '@/components/system-care/apps/RemovalReview.vue';
import CacheReview from '@/components/system-care/cleanup/CacheReview.vue';
import type { SystemCareContext } from '@/lib/system-care/contract';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const context: SystemCareContext = {
  tabId: 'review',
  revision: 1,
  visible: true,
  busy: false,
  error: '',
  snapshot: null,
  folder: null,
};
const props = { context, token: 'opaque-entry', name: 'Example Studio' };
const match = {
  plan: 'internal-plan',
  name: props.name,
  detail: 'Example app',
  state: 'ready',
  method: 'trash',
  leftovers: false,
};
const byId = (id: string) => '[data-testid="sc-app-' + id + '"]';
enableAutoUnmount(afterEach);
beforeEach(() => call.mockReset().mockResolvedValue(null));

describe('Review uninstall', () => {
  it.each([
    ['trash', 'Move to Trash'],
    ['msi', 'Open Windows Installer'],
    ['flatpak', 'Uninstall Flatpak'],
  ])('confirms the exact app before a %s request and verifies separately', async (method, label) => {
    const preview = { ...match, method };
    call
      .mockResolvedValueOnce(preview)
      .mockResolvedValueOnce({ ...preview, state: 'requested' })
      .mockResolvedValueOnce({ ...preview, state: 'present' })
      .mockResolvedValueOnce({ ...preview, state: 'absent', leftovers: true });
    const wrapper = mount(RemovalReview, { props });
    await wrapper.get(byId('review')).trigger('click');
    await flushPromises();
    expect(call.mock.calls).toEqual([['careAppReview', { token: props.token }]]);
    expect(wrapper.html()).not.toContain('internal-plan');
    const submit = wrapper.get(byId('submit'));
    expect(submit.text()).toContain(label);
    expect(submit.attributes('disabled')).toBeDefined();
    await wrapper.get(byId('saved')).setValue(true);
    if (method === 'trash') {
      expect(wrapper.find(byId('confirmation')).exists()).toBe(false);
    } else {
      await wrapper.get(byId('confirmation')).setValue('example studio');
      expect(submit.attributes('disabled')).toBeDefined();
      await wrapper.get(byId('confirmation')).setValue(props.name);
    }
    expect(submit.attributes('disabled')).toBeUndefined();
    await submit.trigger('click');
    await flushPromises();
    expect(call).toHaveBeenLastCalledWith('careAppRemove', { plan: match.plan, confirmation: props.name });
    expect(wrapper.text()).toContain('Request sent');
    expect(wrapper.find('[data-testid=sc-leftovers]').exists()).toBe(false);
    await wrapper.get(byId('verify')).trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('still exists');
    expect(wrapper.find('[data-testid=sc-leftovers]').exists()).toBe(false);
    await wrapper.get(byId('verify')).trigger('click');
    await flushPromises();
    expect(call).toHaveBeenLastCalledWith('careAppVerify', { plan: match.plan });
    expect(wrapper.find('[data-testid=sc-leftovers]').exists()).toBe(true);
    expect(call.mock.calls.filter(([name]) => name === 'careAppRemove')).toHaveLength(1);
  });
  it('names the other files of the app before the decision, and that they stay', async () => {
    const group = { id: 'one', category: 'Settings', name: 'com.example.Studio', bytes: 2048, partial: false, selected: false };
    call
      .mockResolvedValueOnce({ ...match, related: true })
      .mockResolvedValueOnce({ plan: 'p', appName: props.name, reset: true, copy: false, groups: [group], kept: [] });
    const wrapper = mount(RemovalReview, { props });
    await wrapper.get(byId('review')).trigger('click');
    await flushPromises();
    const others = wrapper.get(byId('others'));
    expect(others.text()).toContain('Its other files stay');
    expect(others.text()).toContain('Settings');
    expect(others.find('input, button').exists()).toBe(false);
    expect(call).not.toHaveBeenCalledWith('careAppTrashRelated', expect.anything());
  });
  it('reveals only the reviewed app via an opaque folder token when available', async () => {
    call.mockResolvedValueOnce({ ...match, method: 'manual' });
    const wrapper = mount(RemovalReview, { props: { ...props, revealToken: 'demo-capability' } });
    await wrapper.get(byId('review')).trigger('click');
    await flushPromises();
    expect(wrapper.find(byId('submit')).exists()).toBe(false);
    await wrapper.get(byId('guide')).trigger('click');
    await flushPromises();
    expect(call).toHaveBeenLastCalledWith('careAppReveal', { token: 'demo-capability' });
    expect(wrapper.text()).toContain('Verify removal');
  });
  it('offers only a system handoff for a manual installation', async () => {
    call.mockResolvedValueOnce({ ...match, method: 'manual' });
    const wrapper = mount(RemovalReview, { props });
    await wrapper.get(byId('review')).trigger('click');
    await flushPromises();
    expect(wrapper.find(byId('submit')).exists()).toBe(false);
    await wrapper.get(byId('guide')).trigger('click');
    expect(call).toHaveBeenLastCalledWith('careManage', { startup: false });
    await flushPromises();
    expect(wrapper.text()).toContain('Verify removal');
  });
  it('discards a late review and hides its name on navigation', async () => {
    let resolve!: (review: typeof match) => void;
    call.mockReturnValueOnce(
      new Promise((done) => {
        resolve = done;
      }),
    );
    const wrapper = mount(RemovalReview, { props });
    await wrapper.get(byId('review')).trigger('click');
    await wrapper.setProps({ context: { ...context, visible: false } });
    resolve(match);
    await flushPromises();
    expect(wrapper.text()).not.toContain(match.name);
    expect(call).toHaveBeenLastCalledWith('careAppDismiss', { plan: match.plan });
  });
  it('requires a new review after a failed request and keeps leftovers locked', async () => {
    call.mockResolvedValueOnce(match).mockRejectedValueOnce(new Error('changed'));
    const wrapper = mount(RemovalReview, { props });
    await wrapper.get(byId('review')).trigger('click');
    await flushPromises();
    await wrapper.get(byId('saved')).setValue(true);
    expect(wrapper.find(byId('confirmation')).exists()).toBe(false);
    await wrapper.get(byId('submit')).trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('Could not confirm');
    expect(wrapper.find(byId('submit')).exists()).toBe(false);
    expect(wrapper.find('[data-testid=sc-leftovers]').exists()).toBe(false);
  });
});

describe('Quick scan', () => {
  it('counts registration types without exposing app names, preselecting items or requesting browser data', async () => {
    call
      .mockResolvedValueOnce({
        sources: [
          { kind: 'app', state: 'checked', entries: [{ name: 'Private name' }] },
          { kind: 'startup', state: 'limited', entries: [{}, {}] },
          { kind: 'background', state: 'unavailable', entries: [] },
        ],
      })
      .mockResolvedValueOnce({
        plan: 'example',
        items: [{ id: 'choice', source: 'Cache', name: 'Item', bytes: 100 }],
        skipped: 0,
        sources: [],
        limited: false,
      });
    const wrapper = mount(CacheReview, { props: { context } });
    expect(call).not.toHaveBeenCalled();
    await wrapper.get('[data-testid=sc-quick]').trigger('click');
    await flushPromises();
    expect(call.mock.calls).toEqual([['careApps'], ['careCaches', { id: expect.any(String), browser: false }]]);
    const summary = wrapper.get('[data-testid=sc-quick-results]');
    expect(summary.text()).not.toContain('Private name');
    expect(summary.findAll('strong').map((item) => item.text())).toEqual(['1', '2', '—']);
    expect(summary.text()).toContain('At least 2');
    expect(summary.text()).toContain('Partial');
    expect(summary.text()).toContain('Unavailable');
    expect(wrapper.text()).toContain('0 selected');
    await wrapper.get('[data-testid=sc-clean-dismiss]').trigger('click');
    expect(call).toHaveBeenLastCalledWith('careDismiss', { plan: 'example' });
    expect(wrapper.find('[data-testid=sc-quick-results]').exists()).toBe(false);
  });
  it('marks unavailable sources and still allows review of a completed cache check', async () => {
    call
      .mockRejectedValueOnce(new Error('apps unavailable'))
      .mockResolvedValueOnce({ plan: 'empty', items: [], skipped: 0, sources: [], limited: false });
    const wrapper = mount(CacheReview, { props: { context } });
    await wrapper.get('[data-testid=sc-quick]').trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('Unavailable');
    expect(wrapper.text()).toContain('No eligible items');
  });
});
