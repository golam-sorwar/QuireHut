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

const expectedInnerSelector: Record<Room, string> = {
  overview: '.in-overview .ov-layer',
  cleanup: '.in-cleanup .cl-spark',
  storage: '.in-storage .st-block',
  apps: '.in-apps .ap-bar',
  performance: '.in-performance .sp-arc',
  privacy: '.in-privacy .pr-scan',
  maintenance: '.in-maintenance .fx-ring',
  safety: '.in-safety .sf-arrow',
};

describe('RoomScene', () => {
  it('renders masked within-icon animations tailored to every Computer Care room without external elements', () => {
    for (const room of rail) {
      const wrapper = mount(RoomScene, {
        props: { room, info: sampleHero },
      });

      const frame = wrapper.get('.icon-frame');
      expect(frame.attributes('style')).toContain('--icon-mask: url(');
      expect(frame.find('img.care-object').exists()).toBe(true);
      expect(frame.find('svg.icon-inner').exists()).toBe(true);
      expect(frame.find(expectedInnerSelector[room]).exists()).toBe(true);
      // No external aura or floating outside chips around the icon.
      expect(wrapper.find('.figure-aura').exists()).toBe(false);
    }
  });

  it('applies active loading class to speed up within-icon animation during a check', () => {
    const wrapper = mount(RoomScene, {
      props: { room: 'performance', info: sampleHero, loading: true },
    });

    expect(wrapper.get('.figure').classes()).toContain('is-loading');
    expect(wrapper.find('.in-performance .sp-arc').exists()).toBe(true);
  });
});
