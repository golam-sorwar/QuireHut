import { mount } from '@vue/test-utils';
import { afterEach, describe, expect, it } from 'vitest';
import RoomScene from '@/components/system-care/RoomScene.vue';
import type { Hero } from '@/lib/system-care/scenes';

const sampleHero: Hero = {
  title: 'Check this computer',
  subtitle: 'Review caches, storage, apps and privacy locally.',
  facts: [['clean', 'App caches', 'Ready to check', 'review']],
  cta: 'Start Care Check',
  task: 'check',
};

describe('RoomScene', () => {
  afterEach(() => {
    delete document.documentElement.dataset.motion;
  });

  it('renders the room icon inside a masked in-app surface sheen and aura without external cards', () => {
    const wrapper = mount(RoomScene, {
      props: { room: 'privacy', info: sampleHero, loading: true },
    });

    const figure = wrapper.get('.figure');
    expect(figure.classes()).toContain('is-privacy');
    expect(figure.classes()).toContain('is-loading');
    expect(figure.find('.figure-aura').exists()).toBe(true);
    expect(figure.find('.figure-sheen').exists()).toBe(true);
    expect(figure.find('.figure-body img.care-object').exists()).toBe(true);
    expect(figure.attributes('style')).toContain('--icon-mask: url(');
  });

  it('tilts the icon stage on pointer move and resets cleanly on leave', async () => {
    const wrapper = mount(RoomScene, {
      props: { room: 'performance', info: sampleHero },
    });

    const figure = wrapper.get('.figure');
    figure.element.getBoundingClientRect = () =>
      ({ left: 0, top: 0, width: 200, height: 200, right: 200, bottom: 200, x: 0, y: 0, toJSON: () => ({}) }) as DOMRect;

    await figure.trigger('pointermove', { clientX: 200, clientY: 0, pointerType: 'mouse' });
    expect(figure.classes()).toContain('is-hovering');
    expect(figure.attributes('style')).toContain('--tilt-x: 6.50deg');
    expect(figure.attributes('style')).toContain('--tilt-y: 6.50deg');

    await figure.trigger('pointerleave');
    expect(figure.classes()).not.toContain('is-hovering');
    expect(figure.attributes('style')).toContain('--tilt-x: 0.00deg');
    expect(figure.attributes('style')).toContain('--tilt-y: 0.00deg');
  });

  it('skips pointer tilt when reduced motion is enabled', async () => {
    document.documentElement.dataset.motion = 'reduced';
    const wrapper = mount(RoomScene, {
      props: { room: 'cleanup', info: sampleHero },
    });

    const figure = wrapper.get('.figure');
    figure.element.getBoundingClientRect = () =>
      ({ left: 0, top: 0, width: 200, height: 200, right: 200, bottom: 200, x: 0, y: 0, toJSON: () => ({}) }) as DOMRect;

    await figure.trigger('pointermove', { clientX: 190, clientY: 10, pointerType: 'mouse' });
    expect(figure.classes()).not.toContain('is-hovering');
    expect(figure.attributes('style')).toContain('--tilt-x: 0.00deg');
  });
});
