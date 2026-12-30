import { mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, describe, expect, it } from 'vitest';
import {
  countUnflattenedHiddenSteps,
  exportGuideMarkdown,
  hasUnflattenedHiddenParts,
  isSafePictureHandle,
  joinSteps,
  moveStep,
  removeStep,
  updateStep,
  type GuideStepItem,
} from '@/capture/guide/guide';
import GuideView from '@/capture/guide/GuideView.vue';

let wrapper: VueWrapper | undefined;

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
  document.body.innerHTML = '';
});

function makeEightSteps(): GuideStepItem[] {
  return Array.from({ length: 8 }, (_, idx) => {
    const n = idx + 1;
    const hex = n.toString(16).padStart(32, '0');
    return {
      id: `step-${n}`,
      heading: `Heading ${n}`,
      text: `Instructions for step ${n}.`,
      pictureHandle: `take/${hex}/preview`,
    };
  });
}

describe('guide picture handle validation', () => {
  it('accepts safe opaque handles and rejects file paths or URLs', () => {
    expect(isSafePictureHandle('take/00000000000000000000000000000001/preview')).toBe(true);
    expect(isSafePictureHandle('still/0000000000000000000000000000000a')).toBe(true);
    expect(isSafePictureHandle('media/abc_123')).toBe(true);
    expect(isSafePictureHandle('pic-42')).toBe(true);

    expect(isSafePictureHandle(null)).toBe(false);
    expect(isSafePictureHandle('')).toBe(false);
    expect(isSafePictureHandle('/Users/alice/Desktop/shot.png')).toBe(false);
    expect(isSafePictureHandle('C:\\Users\\alice\\shot.png')).toBe(false);
    expect(isSafePictureHandle('../secret/shot.png')).toBe(false);
    expect(isSafePictureHandle('~/Pictures/shot.png')).toBe(false);
    expect(isSafePictureHandle('file:///tmp/shot.png')).toBe(false);
    expect(isSafePictureHandle('https://example.test/shot.png')).toBe(false);
    expect(isSafePictureHandle('Users/alice/shot')).toBe(false);
    expect(isSafePictureHandle('shot.png')).toBe(false);
  });
});

describe('guide editing operations on an 8-step guide', () => {
  it('reorders steps without mutating the original list', () => {
    const original = makeEightSteps();
    const moved = moveStep(original, 0, 3);

    expect(moved.map((s) => s.id)).toEqual(['step-2', 'step-3', 'step-4', 'step-1', 'step-5', 'step-6', 'step-7', 'step-8']);
    expect(original.map((s) => s.id)).toEqual(makeEightSteps().map((s) => s.id));

    expect(moveStep(original, -1, 2).map((s) => s.id)).toEqual(original.map((s) => s.id));
    expect(moveStep(original, 2, 99).map((s) => s.id)).toEqual(original.map((s) => s.id));
    expect(moveStep(original, 4, 4).map((s) => s.id)).toEqual(original.map((s) => s.id));
  });

  it('joins adjacent steps and preserves picture handle and hidden areas', () => {
    const steps = makeEightSteps();
    steps[1] = {
      ...steps[1]!,
      pictureHandle: null,
      hiddenAreas: [{ x: 0.1, y: 0.1, w: 0.2, h: 0.1 }],
    };
    steps[2] = {
      ...steps[2]!,
      hiddenAreas: [{ x: 0.4, y: 0.4, w: 0.3, h: 0.2 }],
    };

    const joined = joinSteps(steps, 1);
    expect(joined).toHaveLength(7);
    expect(joined[1]).toEqual({
      id: 'step-2',
      heading: 'Heading 2',
      text: 'Instructions for step 2.\n\nInstructions for step 3.',
      pictureHandle: steps[2]!.pictureHandle,
      hiddenAreas: [
        { x: 0.1, y: 0.1, w: 0.2, h: 0.1 },
        { x: 0.4, y: 0.4, w: 0.3, h: 0.2 },
      ],
    });

    expect(joinSteps(steps, 7)).toHaveLength(8);
    expect(joinSteps(steps, -1)).toHaveLength(8);
  });

  it('removes a step by id without affecting the others', () => {
    const original = makeEightSteps();
    const after = removeStep(original, 'step-5');

    expect(after).toHaveLength(7);
    expect(after.map((s) => s.id)).toEqual(['step-1', 'step-2', 'step-3', 'step-4', 'step-6', 'step-7', 'step-8']);
    expect(original).toHaveLength(8);
  });

  it('updates heading, text, picture handle, and hidden areas while keeping id immutable', () => {
    const original = makeEightSteps();
    const updated = updateStep(original, 'step-4', {
      heading: 'Verify settings',
      text: 'Confirm offline mode is enabled.',
      pictureHandle: 'pic-verified',
      hiddenAreas: [{ x: 0.2, y: 0.3, w: 0.1, h: 0.05 }],
    });

    expect(updated[3]).toEqual({
      id: 'step-4',
      heading: 'Verify settings',
      text: 'Confirm offline mode is enabled.',
      pictureHandle: 'pic-verified',
      hiddenAreas: [{ x: 0.2, y: 0.3, w: 0.1, h: 0.05 }],
    });
    expect(original[3]!.heading).toBe('Heading 4');
  });

  it('detects unflattened hidden parts across steps', () => {
    const clean = makeEightSteps();
    expect(hasUnflattenedHiddenParts(clean)).toBe(false);
    expect(countUnflattenedHiddenSteps(clean)).toBe(0);

    const flagged = updateStep(clean, 'step-3', {
      hiddenAreas: [{ x: 0.1, y: 0.2, w: 0.3, h: 0.1 }],
    });
    const flaggedTwo = updateStep(flagged, 'step-7', {
      hiddenAreas: [
        { x: 0.2, y: 0.2, w: 0.1, h: 0.1 },
        { x: 0.5, y: 0.5, w: 0.2, h: 0.1 },
      ],
    });

    expect(hasUnflattenedHiddenParts(flagged)).toBe(true);
    expect(countUnflattenedHiddenSteps(flagged)).toBe(1);
    expect(countUnflattenedHiddenSteps(flaggedTwo)).toBe(2);
  });
});

describe('exportGuideMarkdown', () => {
  it('writes clean numbered Markdown with no branding and omits unsafe paths', () => {
    const steps = makeEightSteps();
    steps[2] = {
      ...steps[2]!,
      pictureHandle: '/Users/alice/Desktop/private.png',
    };
    steps[5] = {
      ...steps[5]!,
      pictureHandle: null,
    };

    const md = exportGuideMarkdown('Set up workspace', steps);

    expect(md).toContain('# Set up workspace');
    expect(md).toContain('## 1. Heading 1');
    expect(md).toContain('## 8. Heading 8');
    expect(md).toContain(`![Heading 1](${steps[0]!.pictureHandle})`);
    expect(md).toContain('Instructions for step 1.');
    expect(md).not.toContain('/Users/alice/Desktop/private.png');
    expect(md).not.toContain('private.png');
    expect(md.toLowerCase()).not.toContain('quirehut');
  });

  it('notes unflattened hidden parts at the top and on each affected step', () => {
    const steps = updateStep(makeEightSteps(), 'step-2', {
      hiddenAreas: [{ x: 0.1, y: 0.1, w: 0.2, h: 0.2 }],
    });

    const md = exportGuideMarkdown('Privacy Guide', steps);
    expect(md).toContain('1 step has hidden parts that must be flattened');
    expect(md).toContain('This step has 1 hidden part. Flatten before export');
    expect(md.toLowerCase()).not.toContain('quirehut');
  });
});

describe('GuideView.vue interactions', () => {
  it('renders an 8-step guide, edits heading/body, reorders, joins, marks, removes, and exports', async () => {
    const steps = makeEightSteps();
    wrapper = mount(GuideView, {
      props: {
        title: 'Team Setup',
        steps,
      },
    });

    expect(wrapper.findAll('.step-card')).toHaveLength(8);
    expect(wrapper.find('[role="alert"]').exists()).toBe(false);

    const firstImg = wrapper.find('.step-preview img');
    expect(firstImg.exists()).toBe(true);
    expect(firstImg.attributes('src')).toBe(`/ffmedia/${steps[0]!.pictureHandle}`);

    await wrapper.get('input[aria-label="Step 1 heading"]').setValue('Open preferences');
    await wrapper.get('textarea[aria-label="Step 1 text"]').setValue('Click the gear icon.');

    await wrapper.get('button[aria-label="Move step 1 down"]').trigger('click');
    let emittedSteps = wrapper.emitted('update:steps')?.at(-1)?.[0] as GuideStepItem[];
    expect(emittedSteps.map((s) => s.id).slice(0, 3)).toEqual(['step-2', 'step-1', 'step-3']);
    expect(emittedSteps[1]!.heading).toBe('Open preferences');
    expect(emittedSteps[1]!.text).toBe('Click the gear icon.');

    await wrapper.get('button[aria-label="Join step 2 with next"]').trigger('click');
    emittedSteps = wrapper.emitted('update:steps')?.at(-1)?.[0] as GuideStepItem[];
    expect(emittedSteps).toHaveLength(7);
    expect(emittedSteps[1]!.text).toContain('Click the gear icon.');
    expect(emittedSteps[1]!.text).toContain('Instructions for step 3.');

    await wrapper.get('button[aria-label="Mark or hide parts in step 1"]').trigger('click');
    expect(wrapper.emitted('mark-step')).toEqual([['step-2']]);

    await wrapper.get('button[aria-label="Remove step 1"]').trigger('click');
    emittedSteps = wrapper.emitted('update:steps')?.at(-1)?.[0] as GuideStepItem[];
    expect(emittedSteps).toHaveLength(6);

    for (const [format, label] of [
      ['markdown', 'Markdown'],
      ['pdf', 'PDF'],
      ['word', 'Word'],
      ['html', 'HTML'],
      ['note', 'Note'],
    ] as const) {
      await wrapper.get(`button[aria-label="Export as ${label}"]`).trigger('click');
      const lastExport = wrapper.emitted('export')?.at(-1) as [string, string];
      expect(lastExport[0]).toBe(format);
      expect(lastExport[1]).toContain('# Team Setup');
      expect(lastExport[1]).toContain('## 1. Open preferences');
      expect(lastExport[1].toLowerCase()).not.toContain('quirehut');
    }
  });

  it('warns clearly before export when hidden parts are unflattened and blocks unsafe image previews', async () => {
    const steps: GuideStepItem[] = [
      {
        id: 'unsafe-1',
        heading: 'Secret screen',
        text: 'Cover the token before sharing.',
        pictureHandle: '/Users/alice/secret.png',
        hiddenAreas: [{ x: 0.2, y: 0.2, w: 0.4, h: 0.1 }],
      },
      {
        id: 'safe-2',
        heading: 'Done',
        text: 'All clear.',
        pictureHandle: 'still/00000000000000000000000000000002',
      },
    ];

    wrapper = mount(GuideView, {
      props: {
        title: 'Security Steps',
        steps,
      },
    });

    const alert = wrapper.get('[role="alert"]');
    expect(alert.text()).toContain('1 step has hidden parts');
    expect(alert.text().toLowerCase()).toContain('flatten');

    const imgs = wrapper.findAll('.step-preview img');
    expect(imgs).toHaveLength(1);
    expect(imgs[0]!.attributes('src')).toBe('/ffmedia/still/00000000000000000000000000000002');
    expect(wrapper.text()).not.toContain('/Users/alice/secret.png');

    await wrapper.get('button[aria-label="Export as Markdown"]').trigger('click');
    const [format, markdown] = wrapper.emitted('export')?.at(-1) as [string, string];
    expect(format).toBe('markdown');
    expect(markdown).toContain('hidden parts that must be flattened');
    expect(markdown).not.toContain('/Users/alice/secret.png');
    expect(markdown.toLowerCase()).not.toContain('quirehut');
  });

  it('supports Alt+ArrowUp and Alt+ArrowDown keyboard reordering on steps', async () => {
    wrapper = mount(GuideView, {
      props: {
        title: 'Keyboard Guide',
        steps: makeEightSteps(),
      },
    });

    const secondCard = wrapper.findAll('.step-card')[1]!;
    await secondCard.trigger('keydown', { key: 'ArrowUp', altKey: true });

    let emitted = wrapper.emitted('update:steps')?.at(-1)?.[0] as GuideStepItem[];
    expect(emitted[0]!.id).toBe('step-2');
    expect(emitted[1]!.id).toBe('step-1');

    const firstCard = wrapper.findAll('.step-card')[0]!;
    await firstCard.trigger('keydown', { key: 'ArrowDown', altKey: true });

    emitted = wrapper.emitted('update:steps')?.at(-1)?.[0] as GuideStepItem[];
    expect(emitted[0]!.id).toBe('step-1');
    expect(emitted[1]!.id).toBe('step-2');
  });
});
