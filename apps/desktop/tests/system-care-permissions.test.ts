import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import AccessReview from '@/components/system-care/privacy/AccessReview.vue';
import { settings, saveSettings, savingSettings } from '@/lib/store';
import { macSteps, statusFor } from '@/lib/system-care/privacy/permissions';

vi.mock('@/lib/store', async () => {
  const { reactive, ref } = await import('vue');
  const settings = reactive({});
  return {
    settings,
    savingSettings: ref(0),
    saveSettings: vi.fn(async (patch) => {
      Object.assign(settings, patch);
    }),
  };
});
const check = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', () => ({ call: check }));
const row = (id: string) => '[data-testid=sc-permission-' + id + ']';
const folders = ['documents', 'desktop', 'downloads'].map((id) => ({ id, status: 'allowed' }));
const panel = () => mount(AccessReview, { props: { platform: 'macos' } });
beforeEach(() => {
  Object.assign(settings, { careFolderChoice: undefined, careProtectedChoice: undefined });
  savingSettings.value = 0;
});
afterEach(() => {
  check.mockReset();
  vi.clearAllMocks();
});

describe('Computer Care permissions', () => {
  it('runs no checks on arrival or refusal and remembers both refusals', async () => {
    const p = panel();
    for (const scope of ['folders', 'protected']) {
      await p.get(row(scope)).trigger('click');
      await p.get(row('review')).trigger('click');
      await p.get(row('skip')).trigger('click');
      await flushPromises();
      expect(p.text()).toContain("We'll show everything else");
      expect(p.get(row(scope)).text()).toContain('Checks off');
    }
    expect(saveSettings).toHaveBeenNthCalledWith(1, { careFolderChoice: false });
    expect(saveSettings).toHaveBeenNthCalledWith(2, { careProtectedChoice: false });
    p.unmount();
    const back = panel();
    expect(back.text()).toContain('Checks are off');
    expect(back.find(row('continue')).exists()).toBe(false);
    expect(check).not.toHaveBeenCalled();
    back.unmount();
  });

  it('names partly accessible folders and checks only the chosen scope', async () => {
    const p = panel();
    check.mockResolvedValueOnce([folders[0], { id: 'desktop', status: 'blocked' }, { id: 'downloads', status: 'missing' }]);
    await p.get(row('review')).trigger('click');
    expect(check).not.toHaveBeenCalled();
    await p.get(row('continue')).trigger('click');
    await flushPromises();
    expect(check).toHaveBeenCalledWith('careAccess', { protected: false });
    expect(p.text()).toContain('Partly allowed');
    expect(p.text()).toContain('Desktop · Not allowed');
    expect(p.text()).toContain('Downloads · Not checked');
    expect(p.text()).toContain("Your Mac didn't let us look here.");
    await p.get(row('off')).trigger('click');
    await flushPromises();
    expect(p.text()).not.toContain('Partly allowed');
    p.unmount();
  });

  it('rechecks once on return and discards revoked evidence', async () => {
    const p = panel();
    await p.get(row('protected')).trigger('click');
    expect(p.find('[data-testid=sc-system-privacy]').exists()).toBe(false);
    check.mockResolvedValueOnce([{ id: 'protected', status: 'allowed' }]);
    await p.get(row('review')).trigger('click');
    await p.get(row('continue')).trigger('click');
    await flushPromises();
    expect(saveSettings).toHaveBeenCalledWith({ careProtectedChoice: true });
    expect(check).toHaveBeenCalledWith('careAccess', { protected: true });
    expect(p.get(row('protected')).text()).toContain('Allowed');
    check.mockResolvedValueOnce(null).mockResolvedValueOnce([{ id: 'protected', status: 'blocked' }]);
    await p.get('[data-testid=sc-system-privacy]').trigger('click');
    await flushPromises();
    expect(check).toHaveBeenCalledWith('careAccessSettings');
    window.dispatchEvent(new Event('focus'));
    await flushPromises();
    window.dispatchEvent(new Event('focus'));
    expect(check).toHaveBeenCalledTimes(3);
    expect(p.text()).toContain('no longer allows');
    p.unmount();
  });

  it('ignores a pending result after opting out and does not remember a grant', async () => {
    settings.careFolderChoice = true;
    const p = panel();
    expect(p.get(row('folders')).text()).toContain('Asks when needed');
    let done = () => {};
    check.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          done = () => resolve(folders);
        }),
    );
    await p.get(row('check')).trigger('click');
    settings.careFolderChoice = false;
    done();
    await flushPromises();
    expect(p.get(row('folders')).text()).not.toContain('Allowed');
    p.unmount();
  });
  it('opens Files and Folders only on demand and handles a quick return before settings resolve', async () => {
    settings.careFolderChoice = true;
    const p = panel();
    let finish = () => {};
    check
      .mockImplementationOnce(
        () =>
          new Promise<void>((resolve) => {
            finish = resolve;
          }),
      )
      .mockResolvedValueOnce(folders);
    await p.get('[data-testid=sc-system-privacy]').trigger('click');
    expect(check).toHaveBeenCalledWith('careFolderSettings');
    window.dispatchEvent(new Event('focus'));
    finish();
    await flushPromises();
    expect(check).toHaveBeenCalledWith('careAccess', { protected: false });
    expect(p.get(row('folders')).text()).toContain('Allowed');
    p.unmount();
  });
  it('shows an unknown permission for a missing folder and never exposes broker errors', async () => {
    settings.careProtectedChoice = true;
    const p = panel();
    await p.get(row('protected')).trigger('click');
    check.mockResolvedValueOnce([{ id: 'protected', status: 'missing' }]).mockRejectedValueOnce(new Error('private-error'));
    await p.get(row('check')).trigger('click');
    await flushPromises();
    expect(p.text()).toContain('permission is unknown');
    expect(p.text()).not.toContain('Not allowed');
    await p.get(row('check')).trigger('click');
    await flushPromises();
    expect(p.text()).not.toContain('private-error');
    expect(p.text()).toContain('Couldn’t check access');
    p.unmount();
  });
  it('loads version guidance only when requested, without any access probe', async () => {
    const p = panel();
    check.mockResolvedValueOnce({ platform: 'macos', osVersion: '12.6' });
    const details = p.get('article details');
    (details.element as HTMLDetailsElement).open = true;
    await details.trigger('toggle');
    await flushPromises();
    expect(p.text()).toContain('System Preferences');
    expect(check.mock.calls.every(([command]) => command === 'careDevice')).toBe(true);
    p.unmount();
  });
  it('never probes after a failed save', async () => {
    const p = panel();
    vi.mocked(saveSettings).mockResolvedValueOnce(undefined);
    await p.get(row('review')).trigger('click');
    await p.get(row('continue')).trigger('click');
    await flushPromises();
    expect(p.text()).toContain('Couldn’t save');
    expect(check).not.toHaveBeenCalled();
    p.unmount();
  });
  it('does not convert absent or ambiguous readings into a denial or grant', () => {
    expect(statusFor('folders', 'macos', folders)).toBe('allowed');
    expect(statusFor('folders', 'macos', [])).toBe('unknown');
    expect(statusFor('protected', 'macos', [{ id: 'protected', status: 'missing' }])).toBe('missing');
    expect(statusFor('protected', 'macos', [{ id: 'protected', status: 'other' }])).toBe('unknown');
    expect(statusFor('folders', 'windows', folders)).toBe('unused');
    expect(macSteps('folders', '12.5')).toContain('System Preferences');
    expect(macSteps('protected', '27.2')).toContain('Applications');
    expect(macSteps('protected', '27.3')).toContain('only the folders');
  });
});
