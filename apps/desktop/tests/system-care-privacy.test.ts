import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import HistoryReview from '@/components/system-care/privacy/HistoryReview.vue';
import PrivacyPanel from '@/components/system-care/privacy/PrivacyPanel.vue';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';
import {
  compareRetention,
  compareSiteScope,
  protection,
  retentionSummary,
  type SiteChoices,
} from '@/lib/system-care/privacy/model';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
afterEach(() => {
  read.mockReset();
});

function local(overrides: Partial<SystemCareSnapshot> = {}): SystemCareContext {
  return {
    tabId: 'local',
    visible: true,
    busy: false,
    error: '',
    revision: 1,
    folder: null,
    snapshot: {
      observedAt: 12345,
      platform: 'linux',
      version: '1',
      scratchFree: null,
      scratchMissing: false,
      temporaryBytes: 12000,
      recoveryCount: 2,
      captureCount: 4,
      unsavedCount: 1,
      activeCount: 0,
      draftCount: 0,
      reservedMemoryMiB: 0,
      encoderSlots: 0,
      keepRecents: false,
      keepUnsaved: false,
      mailAutoStart: 0,
      onBattery: null,
      freeMemoryMiB: null,
      cores: 4,
      folder: null,
      ...overrides,
    },
  };
}

function request(overrides: Partial<SiteChoices> = {}): SiteChoices {
  return {
    browser: 'Firefox',
    profile: 'personal',
    container: 'personal',
    location: 'tab',
    problem: 'cookies',
    period: 'hour',
    boundary: 'exact',
    hosts: 'one',
    category: 'cookies',
    range: 'hour',
    sync: 'local',
    drafts: 'saved',
    ...overrides,
  };
}

describe('site scope comparison', () => {
  it('blocks a shop reset that reaches a related work sign-in without recording either address', () => {
    const scenario = { ...request({ hosts: 'related' }), target: 'shop.example.test', protectedHost: 'work.example.test' };
    const review = compareSiteScope(scenario);
    expect(review.blocked).toBe(true);
    expect(review.reasons.join(' ')).toContain('related hosts');
    expect(JSON.stringify(review)).not.toContain('example.test');
  });

  it('protects other work and personal contexts in either direction', () => {
    for (const profile of ['personal', 'work'] as const) {
      for (const boundary of ['profiles', 'containers', 'windows'] as const) {
        expect(compareSiteScope(request({ profile, container: profile, boundary })).blocked).toBe(true);
      }
    }
  });

  it('requires explicit coverage for each dimension and never accepts unknown sync', () => {
    expect(compareSiteScope(request()).blocked).toBe(false);
    for (const key of Object.keys(request())) {
      expect(compareSiteScope(request({ [key]: '' })).blocked, key).toBe(true);
    }
    expect(compareSiteScope(request({ sync: '' })).reasons.join(' ')).toMatch(/sync impact is unknown/i);
  });

  it('shows every conflict when an hour becomes all time, other data is included and sync reaches other devices', () => {
    const review = compareSiteScope(request({ range: 'all', category: 'mixed', sync: 'shared' }));
    expect(review.blocked).toBe(true);
    expect(review.reasons).toEqual([
      expect.stringContaining('isolate cookies'),
      expect.stringContaining('All time'),
      expect.stringContaining('other devices'),
    ]);
  });

  it('keeps an independent app, a recovery profile and unfinished work outside a browser reset', () => {
    expect(compareSiteScope(request({ location: 'app' })).reasons.join(' ')).toContain('web app');
    expect(compareSiteScope(request({ profile: 'recovery' })).reasons).toContain(protection.recovery);
    expect(compareSiteScope(request({ drafts: 'open' })).reasons).toContain(protection.draft);
  });
});

describe('local retention and sharing', () => {
  it('separates switches from retained records and never presents missing observations as zero', async () => {
    const panel = mount(PrivacyPanel, { props: { context: local() } });
    expect(panel.find('[data-testid=sc-privacy-baseline]').exists()).toBe(false);
    await panel.get('[data-testid=sc-privacy-review]').trigger('click');
    expect(panel.findAll('.badge').map((item) => item.text())).toEqual(['Off', 'Off']);
    expect(panel.text()).toContain('tries to clear');
    expect(panel.text()).toContain('Existing entries · Not checked');
    expect(panel.findAll('.num').map((item) => item.text())).toEqual(['1', '2', '4', '0', '12 KB']);
    await panel.setProps({ context: local({ captureCount: null, temporaryBytes: null, keepUnsaved: true }) });
    expect(panel.findAll('.num').map((item) => item.text())).toEqual(['1', '2', 'Not checked', '0', 'Not checked']);
    await panel.setProps({ context: { ...local(), snapshot: null, busy: true } });
    expect(panel.text()).toContain('Checking local settings');
    expect(panel.text()).not.toContain('12 KB');
    panel.unmount();
  });

  it('excludes filenames, drafts, accounts and label payloads from the summary, display and logs', async () => {
    const raw = {
      ...local().snapshot!,
      folder: {
        free: null,
        samePool: null,
        logical: 4,
        allocated: null,
        files: 1,
        directories: 0,
        skipped: 0,
        linked: 0,
        truncated: false,
        rows: [{ name: 'private-test.pdf', directory: false, files: 1, logical: 4, allocated: null, skipped: 0 }],
      },
      account: 'private-test@example.test',
      draft: 'private-test draft',
      payload: 'private-test code',
    };
    const log = vi.spyOn(console, 'log').mockImplementation(() => {});
    const panel = mount(PrivacyPanel, { props: { context: { ...local(), snapshot: raw } } });
    try {
      const report = JSON.stringify(retentionSummary(raw));
      expect(report).not.toContain('private-test');
      expect(report).not.toContain('folder');
      await panel.get('[data-testid=sc-task-sharing]').trigger('click');
      const picker = panel.get('[data-testid="sc-privacy-sharing"]');
      await picker.setValue('label');
      expect(panel.text()).toContain('masked password can still be encoded');
      await picker.setValue('provenance');
      expect(panel.text()).toContain('lose that protection');
      await picker.setValue('report');
      expect(panel.text()).toContain('entire export');
      expect(panel.html()).not.toContain('private-test');
      expect(log).not.toHaveBeenCalled();
      expect(panel.emitted('request')).toBeUndefined();
    } finally {
      log.mockRestore();
      panel.unmount();
    }
  });

  it('discards stale scope answers and leaves no persistent review between tabs or visits', async () => {
    const saved = vi.spyOn(Storage.prototype, 'setItem');
    const panel = mount(PrivacyPanel, { props: { context: local() } });
    const other = mount(PrivacyPanel, { props: { context: { ...local(), tabId: 'other' } } });
    const field = (name: string) => `[data-testid="sc-privacy-${name}"]`;
    try {
      await panel.get(field('site')).trigger('click');
      for (const [key, value] of Object.entries(request())) await panel.get(field(key)).setValue(value);
      expect(panel.get(field('decision')).text()).toContain('Your choices match');
      await panel.get(field('profile')).setValue('work');
      expect(panel.get(field('decision')).text()).toContain('Stop before resetting');
      expect(panel.get<HTMLSelectElement>(field('sync')).element.value).toBe('');
      await other.get(field('site')).trigger('click');
      expect(other.get<HTMLSelectElement>(field('profile')).element.value).toBe('');
      await panel.get('[data-testid=sc-task-back]').trigger('click');
      expect(panel.find(field('profile')).exists()).toBe(false);
      await panel.get(field('site')).trigger('click');
      expect(panel.get<HTMLSelectElement>(field('profile')).element.value).toBe('');
      expect(saved).not.toHaveBeenCalled();
      expect(panel.emitted('request')).toBeUndefined();
    } finally {
      saved.mockRestore();
      panel.unmount();
      other.unmount();
    }
  });
});

describe('Recent list preview, change and undo', () => {
  const selector = (step: string) => '[data-testid="sc-history-' + step + '"]';
  const review = () => mount(HistoryReview, { props: { context: local({ keepRecents: true }) } });

  it('checks counts on request, confirms the exact list and refreshes History after clear and undo', async () => {
    const panel = review();
    expect(read).not.toHaveBeenCalled();
    read
      .mockResolvedValueOnce({ count: 2, restorable: 0, token: 'private-preview' })
      .mockResolvedValueOnce({ count: 0, restorable: 2, token: 'private-undo' })
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce({ count: 3, restorable: 0, token: '' })
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([]);
    await panel.get(selector('preview')).trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('Existing entries · 2');
    expect(panel.html()).not.toContain('private-preview');
    await panel.get(selector('clear')).trigger('click');
    expect(panel.get('[role=dialog]').text()).toContain('2 entries');
    expect(panel.get('[role=dialog]').text()).toContain('the list of tabs from your last day');
    await panel.get(selector('cancel')).trigger('click');
    expect(read.mock.calls).toEqual([['careHistory', { action: 'preview' }]]);
    await panel.get(selector('clear')).trigger('click');
    await panel.get(selector('confirm')).trigger('click');
    await flushPromises();
    expect(panel.find(selector('clear')).exists()).toBe(false);
    expect(panel.text()).toContain('2 entries held in memory');
    expect(panel.html()).not.toContain('private-undo');
    await panel.get(selector('undo')).trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('Existing entries · 3');
    expect(panel.find(selector('clear')).exists()).toBe(false);
    expect(read.mock.calls).toEqual([
      ['careHistory', { action: 'preview' }],
      ['careHistory', { action: 'clear', token: 'private-preview' }],
      ['history'],
      ['lastTabs', { ask: { act: 'forget' } }],
      ['careHistory', { action: 'undo', token: 'private-undo' }],
      ['history'],
      ['lastTabs', { ask: { act: 'list', day: expect.any(String) } }],
      ['lastTabs', { ask: { act: 'keep', day: expect.any(String), tabs: [] } }],
    ]);
    panel.unmount();
  });

  it('rediscovers the pending copy and discards it only after confirmation', async () => {
    read
      .mockResolvedValueOnce({ count: 1, restorable: 3, token: 'pending' })
      .mockResolvedValueOnce({ count: 1, restorable: 0, token: '' });
    const panel = review();
    await panel.get(selector('preview')).trigger('click');
    await flushPromises();
    expect(panel.find(selector('clear')).exists()).toBe(false);
    await panel.get(selector('release')).trigger('click');
    expect(read).toHaveBeenCalledTimes(1);
    expect(panel.get('[role=dialog]').text()).toContain('permanently discards');
    await panel.get(selector('confirm')).trigger('click');
    await flushPromises();
    expect(read.mock.calls).toEqual([
      ['careHistory', { action: 'preview' }],
      ['careHistory', { action: 'release', token: 'pending' }],
    ]);
    expect(panel.text()).toContain('Existing entries · 1');
    expect(panel.find(selector('undo')).exists()).toBe(false);
    panel.unmount();
  });

  it('invalidates an expired preview and never displays native errors or offers an empty clear', async () => {
    read
      .mockResolvedValueOnce({ count: 1, restorable: 0, token: 'expired' })
      .mockRejectedValueOnce(new Error('private-test'))
      .mockResolvedValueOnce({ count: 0, restorable: 0, token: 'empty' });
    const panel = review();
    await panel.get(selector('preview')).trigger('click');
    await flushPromises();
    await panel.get(selector('clear')).trigger('click');
    await panel.get(selector('confirm')).trigger('click');
    await flushPromises();
    expect(panel.get('[role=alert]').text()).toContain('Check again');
    expect(panel.html()).not.toContain('private-test');
    expect(panel.find(selector('clear')).exists()).toBe(false);
    await panel.get(selector('preview')).trigger('click');
    await flushPromises();
    expect(panel.text()).toContain('Existing entries · 0');
    expect(panel.find(selector('clear')).exists()).toBe(false);
    panel.unmount();
  });

  it('dismisses confirmations on a new revision and leaves disabled history alone', async () => {
    read.mockResolvedValueOnce({ count: 1, restorable: 0, token: 'active' });
    const panel = review();
    await panel.get(selector('preview')).trigger('click');
    await flushPromises();
    await panel.get(selector('clear')).trigger('click');
    await panel.setProps({ context: { ...local(), revision: 2 } });
    expect(panel.find('[role=dialog]').exists()).toBe(false);
    expect(panel.find(selector('preview')).exists()).toBe(false);
    expect(read).toHaveBeenCalledTimes(1);
    panel.unmount();
  });
});

describe('Private comparisons and manual checks', () => {
  it('reports lost coverage separately from changes in retention', () => {
    const baseline = retentionSummary(local().snapshot!);
    const latest = retentionSummary(local({ captureCount: null, keepRecents: true }).snapshot!);
    expect(compareRetention(baseline, latest)).toEqual([
      { key: 'keepRecents', label: 'Recent files', earlier: false, now: true, uncertain: false },
      { key: 'captureCount', label: 'Capture folders', earlier: 4, now: null, uncertain: true },
    ]);
  });

  it('keeps only an explicit reading and drops it when the panel is hidden', async () => {
    const panel = mount(PrivacyPanel, { props: { context: local() } });
    await panel.get('[data-testid=sc-task-records]').trigger('click');
    await panel.get('[data-testid=sc-privacy-baseline]').trigger('click');
    await panel.setProps({ context: { ...local({ captureCount: null }), revision: 2 } });
    expect(panel.text()).toContain('Coverage changed');
    await panel.setProps({ context: { ...local(), visible: false } });
    expect(panel.text()).not.toContain('Compared with');
    await panel.setProps({ context: local() });
    await panel.get('[data-testid=sc-task-records]').trigger('click');
    expect(panel.text()).not.toContain('Compared with');
    expect(panel.find('[data-testid=sc-privacy-baseline]').exists()).toBe(true);
    panel.unmount();
  });

  it('resets sharing checks for another output and keeps permission checks behind a choice', async () => {
    const panel = mount(PrivacyPanel, { props: { context: local() } });
    expect(panel.find('.check input').exists()).toBe(false);
    expect(panel.find('[aria-label="Permission to review"]').exists()).toBe(false);
    expect(panel.find('details[open]').exists()).toBe(false);
    await panel.get('[data-testid=sc-task-sharing]').trigger('click');
    await panel.get('.check input').setValue(true);
    expect(panel.text()).toContain('1 of 3 reviewed');
    await panel.get('[data-testid=sc-privacy-sharing]').setValue('label');
    expect(panel.text()).toContain('0 of 3 reviewed');
    await panel.get('[data-testid=sc-task-back]').trigger('click');
    await panel.get('[data-testid=sc-task-permissions]').trigger('click');
    await panel.get('[data-testid=sc-permission-picker]').trigger('click');
    expect(panel.emitted('request')).toEqual([[{ type: 'choose-folder' }]]);
    expect(panel.text()).toContain('Not needed here');
    expect(read).not.toHaveBeenCalled();
    panel.unmount();
  });
});
