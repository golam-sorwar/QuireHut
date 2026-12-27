import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AppLocation } from '@/bindings/AppLocation';
import AppInventoryReview from '@/components/system-care/apps/AppInventoryReview.vue';
import { compareInventory } from '@/lib/system-care/apps/inventory';
import { compareApps, comparisonLimit } from '@/lib/system-care/apps/insights';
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
const inventory = {
  observedAt: 1000,
  sources: [
    source('app', ['Atlas', 'Beta']),
    source('app', ['Atlas'], false),
    source('background', ['Atlas Helper']),
    source('startup', ['Beta']),
    source('data', ['Atlas', 'Private']),
  ],
};
const mountPanel = async () => {
  read.mockResolvedValueOnce(inventory);
  const panel = mount(AppInventoryReview, { props: { context } });
  await panel.get('[data-testid=sc-task-compare]').trigger('click');
  await flushPromises();
  return panel;
};
describe('Comparing several app entries before a change', () => {
  it('counts shared helpers and data once and includes conflicts with unselected installations', () => {
    const rows = compareInventory(inventory, null);
    const atlas = rows.filter((row) => row.name === 'Atlas' && row.source.kind === 'app');
    const one = compareApps(rows, [atlas[0]!.id]);
    expect(one.shared).toBe(2);
    expect(one.outside).toBe(2);
    expect(one.links.every((match) => match.mixedScope)).toBe(true);
    const both = compareApps(
      rows,
      atlas.map((row) => row.id),
    );
    expect(both.outside).toBe(0);
    expect(both.selected).toHaveLength(2);
    expect(both.computerWide).toBe(1);
    expect(both.repeated).toBe(2);
    expect(both.links).toHaveLength(2);
    expect(both.links.map((item) => item.row.source.kind).sort()).toEqual(['background', 'data']);
  });
  it('excludes earlier and non-app rows from selection and bounds a large selection', () => {
    const rows = compareInventory(
      {
        observedAt: 1200,
        sources: [
          source(
            'app',
            Array.from({ length: 20 }, (_, i) => 'Example' + i),
          ),
          source('background', ['Example']),
        ],
      },
      inventory,
    );
    expect(
      compareApps(
        rows,
        rows.filter((r) => !r.current || r.source.kind !== 'app').map((r) => r.id),
      ).selected,
    ).toEqual([]);
    const current = rows.filter((r) => r.current && r.source.kind === 'app');
    expect(
      compareApps(
        rows,
        current.map((r) => r.id),
      ).selected,
    ).toHaveLength(comparisonLimit);
  });
  it('starts empty and preserves the chosen rows through search but clears the list when scope changes', async () => {
    const panel = await mountPanel();
    const cards = () => panel.findAll('.selection li');
    expect(cards()).toHaveLength(0);
    await panel.get('.picker input').setValue(true);
    expect(cards()).toHaveLength(1);
    expect(panel.text()).toContain('An app outside the selection also matches');
    expect(panel.get('[data-testid=sc-shared-items]').findAll('li')).toHaveLength(2);
    await panel.get('[aria-label="Find an app to compare"]').setValue('Beta');
    await panel.get('.picker input').setValue(true);
    expect(cards()).toHaveLength(2);
    await panel.get('[aria-label="Comparison scope"]').setValue('shared');
    expect(cards()).toHaveLength(0);
    expect(panel.html()).not.toContain('Private');
    expect(panel.html()).not.toContain('key-Atlas');
    expect(read.mock.calls).toEqual([['careApps']]);
    panel.unmount();
  });
  it('discards the comparison when refreshed even when the new inventory has the same row IDs', async () => {
    const panel = await mountPanel();
    await panel.get('.picker input').setValue(true);
    read.mockResolvedValueOnce(inventory);
    await panel.get('[data-testid=sc-apps-scan]').trigger('click');
    await flushPromises();
    expect(panel.find('.selection').exists()).toBe(false);
    expect(read.mock.calls).toEqual([['careApps'], ['careApps']]);
    panel.unmount();
  });
  it('opens only the selected app details and leaves the uninstall review untouched', async () => {
    const panel = await mountPanel();
    for (const input of panel.findAll('.picker input')) await input.setValue(true);
    expect(panel.find('[data-testid=sc-app-review]').exists()).toBe(false);
    await panel.get('[aria-label^="Open details for Beta"]').trigger('click');
    await flushPromises();
    expect(panel.get('.preview h3').text()).toBe('Beta');
    expect(panel.find('[data-testid=sc-app-review]').exists()).toBe(true);
    expect(panel.find('.selection').exists()).toBe(false);
    expect(read.mock.calls).toEqual([['careApps']]);
    panel.unmount();
  });
});
