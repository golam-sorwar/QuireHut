import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { computed } from 'vue';
import type { CareMonitorStatus } from '@/bindings/CareMonitorStatus';
import { tabVisible } from '@/lib/shortcuts';
import { activeId, notices, start, tabs } from '@/lib/store';
import { background } from '@/lib/system-care/maintenance/background';
import SystemCareView from '@/views/SystemCareView.vue';

const bridge = vi.hoisted(() => ({ tell: undefined as undefined | ((event: unknown) => void) }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: async () => null,
  listen: async (tell: (event: unknown) => void) => void (bridge.tell = tell),
}));

beforeEach(async () => {
  await start().catch(() => {});
  notices.splice(0);
  background.value = null;
});
afterEach(() => {
  tabs.splice(1);
  activeId.value = 'home';
});
const care = () => tabs.find((tab) => tab.kind === 'tool' && tab.tool === 'system-care');

it('opens the overview and the checks from the tray, and nothing it does not know', () => {
  bridge.tell!({ type: 'careOpen', data: 'elsewhere' });
  expect(care()).toBeUndefined();
  bridge.tell!({ type: 'careOpen', data: 'overview' });
  expect(care()).toMatchObject({ values: { section: 'overview' } });
  bridge.tell!({ type: 'careOpen', data: 'monitor' });
  expect(care()).toMatchObject({ values: { section: 'monitor' } });
  expect(activeId.value).toBe(care()!.id);
});

it('shows the background checks in a new tab and in one that is already open', async () => {
  const provide = { [tabVisible]: computed(() => true) };
  const shown = (view: ReturnType<typeof mount>) => view.find('[data-testid="sc-background"]').exists();
  const fresh = mount(SystemCareView, { props: { id: 'a', section: 'monitor', routeSerial: 1 }, global: { provide } });
  await vi.waitFor(() => expect(shown(fresh)).toBe(true));
  await fresh.setProps({ section: 'overview', routeSerial: 2 });
  await flushPromises();
  expect(fresh.get('[role=tab][aria-selected=true]').text()).toContain('Overview');
  await fresh.setProps({ section: 'monitor', routeSerial: 3 });
  await vi.waitFor(() => expect(shown(fresh)).toBe(true));
  fresh.unmount();
});

it('warns about a low home drive in words and leads to the checks', () => {
  const status: CareMonitorStatus = {
    revision: 5,
    running: true,
    error: false,
    lowSpace: false,
    homeLowSpace: true,
    highCpu: false,
    history: [],
    settings: { enabled: true, intervalMinutes: 5, minimumGiB: 2, cpuPercent: 90, mainsOnly: false, quiet: false },
  };
  bridge.tell!({ type: 'careMonitor', data: status });
  expect(notices.at(-1)?.text).toBe('Your home drive is low on space.');
  bridge.tell!({ type: 'careMonitor', data: { ...status, revision: 6 } });
  expect(notices).toHaveLength(1);
  notices[0]!.action!.run();
  expect(care()).toMatchObject({ values: { section: 'monitor' } });
});
