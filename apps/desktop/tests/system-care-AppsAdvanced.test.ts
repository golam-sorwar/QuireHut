import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AppLocation } from '@/bindings/AppLocation';
import type { CareActivity } from '@/bindings/CareActivity';
import AppInventoryReview from '@/components/system-care/apps/AppInventoryReview.vue';
import { appView, remainingData, returnClues, startupAdvice } from '@/lib/system-care/apps/profile';
import { connections, differences, observed, loginMatches, tip } from '@/lib/system-care/apps/insights';
import { compareInventory } from '@/lib/system-care/apps/inventory';
import type { SystemCareContext } from '@/lib/system-care/contract';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
afterEach(() => {
  read.mockReset();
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
const sample: CareActivity = {
  observedAt: 1000,
  elapsedMs: 240,
  partial: true,
  entries: [
    { name: 'ATLAS.exe', instances: 2, cpuPercent: 25, memoryBytes: null },
    { name: 'Unrelated', instances: 1, cpuPercent: 45, memoryBytes: 200 },
  ],
};
function source(kind: AppLocation['kind'], names: string[], account = true): AppLocation {
  return {
    label: kind + 's',
    kind,
    account,
    state: 'checked',
    skipped: 0,
    entries: names.map((name) => ({ name: kind === 'data' ? null : name, token: 'key-' + name, version: null, modified: null })),
  };
}
const current = {
  observedAt: 999,
  sources: [
    source('app', ['Atlas']),
    source('background', ['Atlas Helper']),
    source('startup', ['Atlas']),
    source('data', ['Atlas', 'Unknown']),
  ],
};
const mountPanel = () => mount(AppInventoryReview, { props: { context } });

describe('Related entries and activity', () => {
  it('distinguishes a similar helper label from a matched folder and protects unrelated folders', () => {
    const rows = compareInventory(current, null);
    const app = rows.find((r) => r.source.kind === 'app')!;
    const matches = connections(app, rows);
    expect(matches.map((row) => row.reason)).toEqual(['Same name', 'Same name', 'Similar label']);
    expect(matches.map((row) => row.other.name)).not.toContain('Unknown');
    const data = rows.find((r) => r.source.kind === 'data')!;
    expect(observed(data, sample)).toEqual([]);
    expect(observed(app, sample)).toEqual([sample.entries[0]]);
    expect(tip(app, true)).toContain('Save work');
    expect(tip(data, false)).toContain('Keep these files');
  });
  it('does not use a prefix as a match or infer activity for a missing installation', () => {
    const rows = compareInventory(
      { observedAt: 1, sources: [source('app', ['Atlas Junior']), source('background', ['Atlas Studio Helper'])] },
      current,
    );
    expect(
      observed(
        rows.find((r) => r.name === 'Atlas' && !r.current)!,
        sample,
      ),
    ).toEqual([]);
    expect(
      connections(
        rows.find((r) => r.name === 'Atlas Junior')!,
        rows,
      ),
    ).toEqual([]);
    expect(differences(rows).find((group) => group.name === 'Newly seen')?.count).toBe(2);
  });
  it('opens the specific related entry without starting an uninstall or rescanning', async () => {
    read.mockResolvedValueOnce(current);
    const panel = mountPanel();
    await panel.get('[data-testid=sc-task-app]').trigger('click');
    await flushPromises();
    expect(panel.get('.preview h3').text()).toBe('Atlas');
    const helper = panel.findAll('.relation').find((item) => item.text().includes('Atlas Helper'))!;
    await helper.trigger('click');
    expect(panel.get('.preview h3').text()).toBe('Atlas Helper');
    expect(panel.find('[data-testid=sc-app-review]').exists()).toBe(false);
    expect(panel.html()).not.toContain('key-Atlas');
    expect(read.mock.calls).toEqual([['careApps']]);
    panel.unmount();
  });
  it('measures activity on request and shows only possible process matches', async () => {
    read
      .mockResolvedValueOnce(current)
      .mockResolvedValueOnce(sample)
      .mockResolvedValueOnce({ ...sample, entries: [] });
    const panel = mountPanel();
    await panel.get('[data-testid=sc-task-app]').trigger('click');
    await flushPromises();
    const measure = async () => {
      await panel.get('[data-testid=sc-app-activity]').trigger('click');
      await flushPromises();
    };
    await measure();
    expect(panel.text()).toContain('25% CPU');
    expect(panel.text()).toContain('Memory unknown');
    expect(panel.text()).toContain('Same name only');
    expect(panel.text()).toContain('Partial sample');
    expect(panel.get('[data-testid=sc-process-filter]').element.closest('details')?.open).toBe(false);
    expect(panel.text()).not.toContain('Unrelated');
    await panel.get('[data-testid=sc-process-filter]').trigger('click');
    expect(panel.get('[data-testid=sc-process-filter]').attributes('aria-pressed')).toBe('true');
    await measure();
    expect(panel.text()).toContain('could still be running');
    expect(read.mock.calls).toEqual([['careApps'], ['careActivity'], ['careActivity']]);
    panel.unmount();
  });
  it('drops a late process reading after an inventory refresh and filters the latest changes', async () => {
    let finish!: (value: CareActivity) => void;
    read
      .mockResolvedValueOnce(current)
      .mockReturnValueOnce(
        new Promise<CareActivity>((resolve) => {
          finish = resolve;
        }),
      )
      .mockResolvedValueOnce({ observedAt: 1100, sources: [source('app', ['Atlas', 'New Entry'])] });
    const panel = mountPanel();
    await panel.get('[data-testid=sc-task-app]').trigger('click');
    await flushPromises();
    await panel.get('[data-testid=sc-app-activity]').trigger('click');
    await panel.get('[data-testid=sc-apps-scan]').trigger('click');
    finish(sample);
    await flushPromises();
    expect(panel.text()).not.toContain('25% CPU');
    await panel.get('.filter-chip').trigger('click');
    expect(panel.get('.preview h3').text()).toBe('New Entry');
    expect(panel.get('.filter-chip').attributes('aria-pressed')).toBe('true');
    panel.unmount();
  });
});

describe('App pages and reported metadata', () => {
  it('uses the checked inventory and activity without a second scan or granting removal', async () => {
    const panel = mount(AppInventoryReview, {
      props: { context: { ...context, checkedApps: current, checkedActivity: sample, inventory: 'app' } },
    });
    await flushPromises();
    expect(panel.text()).toContain('25% CPU');
    const page = (name: string) => panel.get('[data-testid=sc-app-page-' + name + ']').trigger('click');
    await page('files');
    expect(panel.text()).toContain('protected');
    expect(panel.get('.relation').text()).toContain('Data match');
    await page('startup');
    expect(panel.text()).toContain('Why did it come back?');
    expect(panel.text()).toContain('background entry');
    await page('remove');
    expect(panel.get('[data-testid=sc-app-review]').isVisible()).toBe(true);
    expect(read).not.toHaveBeenCalled();
    await panel.setProps({ context: { ...context, visible: false } });
    expect(panel.text()).not.toContain('Atlas');
    panel.unmount();
  });
  it('refreshes a counts-only handoff instead of showing an older app list or activity sample', async () => {
    read.mockResolvedValueOnce({ observedAt: 1100, sources: [source('app', ['Plum'])] });
    const panel = mount(AppInventoryReview, {
      props: { context: { ...context, checkedApps: current, checkedActivity: sample, inventory: 'app', refreshInventory: true } },
    });
    await flushPromises();
    expect(read.mock.calls).toEqual([['careApps']]);
    expect(panel.get('.preview h3').text()).toBe('Plum');
    expect(panel.text()).not.toContain('25% CPU');
    panel.unmount();
  });
  it('does not use a modification date as evidence of launch or an unknown size as zero', () => {
    const apps = source('app', ['Atlas', 'Beta', 'Gamma']);
    const at = 100 * 86_400_000;
    Object.assign(apps.entries[0]!, { publisher: 'Studio', sizeBytes: 110 * 1024 * 1024, lastOpened: 100 });
    Object.assign(apps.entries[1]!, { publisher: 'Beta', sizeBytes: 10 * 1024 * 1024, modified: 100 });
    const rows = compareInventory({ observedAt: at, sources: [apps, source('startup', ['Atlas Helper'])] }, null);
    const group = (id: 'large' | 'older' | 'publisher' | 'login') =>
      appView(
        rows.filter((r) => r.source.kind === 'app'),
        id,
        at,
        loginMatches(rows),
      ).map((r) => r.name);
    expect(group('large')).toEqual(['Atlas']);
    expect(group('older')).toEqual(['Atlas']);
    expect(group('publisher')).toEqual(['Beta', 'Atlas']);
    expect(group('login')).toEqual(['Atlas']);
    expect(
      returnClues(
        rows.find((r) => r.name === 'Gamma')!,
        rows,
      )[0],
    ).toContain('do not explain');
    expect(startupAdvice('RunOnce (32-bit)').impact).toContain('pending update');
  });
  it('excludes a remaining installation or a partial check from inferred review groups', () => {
    const data = source('data', ['Atlas']);
    const prior = { observedAt: 1, sources: [source('app', ['Atlas']), data] };
    const left = (...apps: AppLocation[]) =>
      remainingData(compareInventory({ observedAt: 2, sources: [...apps, data] }, prior)).size;
    expect(left(source('app', []))).toBe(1);
    expect(left(source('app', []), source('app', ['Atlas'], false))).toBe(0);
    expect(left({ ...source('app', []), state: 'limited' })).toBe(0);
  });
});
