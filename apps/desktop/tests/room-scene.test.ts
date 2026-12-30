import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import RoomScene from '@/components/system-care/RoomScene.vue';
import { rail, type Hero, type Room } from '@/lib/system-care/scenes';

const sampleHero: Hero = {
  title: 'Check this computer',
  subtitle: 'Review caches, storage, apps and privacy locally.',
  facts: [['clean', 'App caches', 'Ready to check', 'review']],
  cta: 'Start Care Check',
  task: 'check',
};

const expectedInnerCounts: Record<Room, [string, number][]> = {
  overview: [
    ['.in-overview .ov-layer', 6],
    ['.in-overview .ov-roof-trace', 1],
  ],
  cleanup: [
    ['.in-cleanup .cl-spark', 3],
    ['.in-cleanup .cl-sweep', 1],
    ['.in-cleanup .cl-collar', 1],
    ['.in-cleanup .cl-handle', 1],
  ],
  storage: [['.in-storage .st-block', 5]],
  apps: [
    ['.in-apps .ap-bar', 3],
    ['.in-apps .ap-play', 1],
    ['.in-apps .ap-check', 1],
    ['.in-apps .ap-dot', 3],
  ],
  performance: [
    ['.in-performance .sp-arc', 3],
    ['.in-performance .sp-needle', 1],
    ['.in-performance .sp-hub', 1],
  ],
  privacy: [
    ['.in-privacy .pr-scan', 1],
    ['.in-privacy .pr-rim', 1],
    ['.in-privacy .pr-shackle', 1],
    ['.in-privacy .pr-keyhole', 1],
  ],
  maintenance: [
    ['.in-maintenance .fx-ring', 1],
    ['.in-maintenance .fx-rope', 1],
  ],
  safety: [
    ['.in-safety .sf-arrow', 1],
    ['.in-safety .sf-head', 1],
    ['.in-safety .sf-line', 3],
  ],
};

describe('RoomScene', () => {
  it('renders masked within-icon animations aligned to every Computer Care room without external elements', () => {
    for (const room of rail) {
      const wrapper = mount(RoomScene, {
        props: { room, info: sampleHero },
      });

      const frame = wrapper.get('.icon-frame');
      expect(frame.attributes('style')).toContain('--icon-mask: url(');
      expect(frame.find('img.care-object').exists()).toBe(true);
      expect(frame.find('svg.icon-inner').exists()).toBe(true);
      for (const [selector, count] of expectedInnerCounts[room]) {
        expect(frame.findAll(selector)).toHaveLength(count);
      }
      // No external aura or floating outside chips around the icon.
      expect(wrapper.find('.figure-aura').exists()).toBe(false);
    }
  });

  it('scopes SVG gradient and clipPath IDs uniquely across sibling RoomScene instances', () => {
    const wrapper = mount({
      components: { RoomScene },
      data: () => ({ hero: sampleHero }),
      template: '<div><RoomScene room="cleanup" :info="hero" /><RoomScene room="privacy" :info="hero" /></div>',
    });
    const ids = wrapper.findAll('defs [id]').map((el) => el.attributes('id'));
    expect(ids.length).toBeGreaterThan(0);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it('applies active loading class to speed up within-icon animation during a check', () => {
    const wrapper = mount(RoomScene, {
      props: { room: 'performance', info: sampleHero, loading: true },
    });

    expect(wrapper.get('.figure').classes()).toContain('is-loading');
    expect(wrapper.findAll('.in-performance .sp-arc')).toHaveLength(3);
  });
});
