import { mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import RedactPanel from '@/capture/redact/RedactPanel.vue';
import {
  DEFAULT_REDACT_MODE,
  findPrivatePatterns,
  luhnValid,
  shouldShowOriginalNotice,
  toObscureOperation,
  verifyCoveredPixels,
  type RedactBox,
} from '@/capture/redact/redact';

function makeBox(overrides: Partial<RedactBox> = {}): RedactBox {
  return {
    id: 'b1',
    kind: 'email',
    label: 'Email address',
    x: 0.1,
    y: 0.2,
    w: 0.3,
    h: 0.1,
    selected: true,
    ...overrides,
  };
}

function solidBuffer(width: number, height: number, rgb: [number, number, number], alpha = 255): Uint8ClampedArray {
  const data = new Uint8ClampedArray(width * height * 4);
  for (let i = 0; i < width * height; i++) {
    data[i * 4] = rgb[0];
    data[i * 4 + 1] = rgb[1];
    data[i * 4 + 2] = rgb[2];
    data[i * 4 + 3] = alpha;
  }
  return data;
}

describe('private data detection', () => {
  it('validates card numbers with the Luhn check', () => {
    expect(luhnValid('4532015112830366')).toBe(true);
    expect(luhnValid('4532015112830367')).toBe(false);
    expect(luhnValid('4111111111111111')).toBe(true);
    expect(luhnValid('4111111111111112')).toBe(false);
    expect(luhnValid('79927398713')).toBe(true);
    expect(luhnValid('79927398710')).toBe(false);
    expect(luhnValid('1234abcd')).toBe(false);
    expect(luhnValid('7')).toBe(false);
    expect(luhnValid('')).toBe(false);
  });

  it('finds emails, Luhn-valid cards, phone numbers and keys without leaking raw secrets into labels', () => {
    const email = 'pat.example+work@acme.test';
    const validCard = '4532 0151 1283 0366';
    const invalidCard = '4532 0151 1283 0367';
    const phone = '+1 (415) 555-0199';
    const apiKey = 'sk-test-1234567890abcdef1234';
    const sample = `Email ${email}, card ${validCard}, bad ${invalidCard}, call ${phone}, key ${apiKey}.`;

    const hits = findPrivatePatterns(sample);
    expect(hits.map((h) => h.kind)).toEqual(['email', 'card', 'phone', 'key']);

    expect(sample.slice(hits[0]!.start, hits[0]!.end)).toBe(email);
    expect(sample.slice(hits[1]!.start, hits[1]!.end)).toBe(validCard);
    expect(sample.slice(hits[2]!.start, hits[2]!.end)).toBe(phone);
    expect(sample.slice(hits[3]!.start, hits[3]!.end)).toBe(apiKey);

    expect(hits.map((h) => h.label)).toEqual(['Email address', 'Card number', 'Phone number', 'Key or token']);
    for (const secret of [email, validCard, phone, apiKey]) {
      for (const hit of hits) {
        expect(hit.label).not.toContain(secret);
      }
    }
  });

  it('skips invalid-Luhn card numbers and dates instead of reporting them as phones', () => {
    expect(findPrivatePatterns('Invalid card 4111 1111 1111 1112 and date 2026-12-30')).toEqual([]);
    expect(findPrivatePatterns('Plain zeros 0000 0000 0000 0000')).toEqual([]);
  });

  it('detects common token formats as keys', () => {
    const tokens = [
      'ghp_1234567890abcdefghij123456',
      'AKIA1234567890ABCDEF',
      'Bearer eyJhbGciOiJIUzI1NiJ9.payload1234567890.signature',
    ];
    for (const token of tokens) {
      const hits = findPrivatePatterns(`token: ${token}`);
      expect(hits).toHaveLength(1);
      expect(hits[0]!.kind).toBe('key');
      expect(hits[0]!.label).toBe('Key or token');
    }
  });
});

describe('obscure operation and notice helpers', () => {
  it('defaults to solid cover and includes only selected boxes', () => {
    expect(DEFAULT_REDACT_MODE).toBe('solid');
    const boxes = [
      makeBox({ id: 'a', x: 0.1, y: 0.1, w: 0.2, h: 0.1, selected: true }),
      makeBox({ id: 'b', x: 0.5, y: 0.5, w: 0.2, h: 0.1, selected: false }),
      makeBox({ id: 'c', x: 0.8, y: 0.7, w: 0.4, h: 0.2, selected: true }),
    ];

    const op = toObscureOperation(boxes);
    expect(op).not.toBeNull();
    expect(op).toMatchObject({
      op: 'obscure',
      mode: 'opaque',
      colour: '#000000',
    });
    if (op && op.op === 'obscure') {
      expect(op.areas).toHaveLength(2);
      expect(op.areas[0]!.x).toBeCloseTo(0.1);
      expect(op.areas[0]!.y).toBeCloseTo(0.1);
      expect(op.areas[0]!.w).toBeCloseTo(0.2);
      expect(op.areas[0]!.h).toBeCloseTo(0.1);
      expect(op.areas[1]!.x).toBeCloseTo(0.8);
      expect(op.areas[1]!.y).toBeCloseTo(0.7);
      expect(op.areas[1]!.w).toBeCloseTo(0.2);
      expect(op.areas[1]!.h).toBeCloseTo(0.2);
    }
  });

  it('returns null when no boxes are selected and supports blur and pixelate explicitly', () => {
    expect(toObscureOperation([makeBox({ selected: false })])).toBeNull();
    const blurOp = toObscureOperation([makeBox()], 'blur');
    expect(blurOp).toMatchObject({ op: 'obscure', mode: 'blur' });
    if (blurOp && blurOp.op === 'obscure') {
      expect(blurOp.areas[0]!.x).toBeCloseTo(0.1);
      expect(blurOp.areas[0]!.y).toBeCloseTo(0.2);
      expect(blurOp.areas[0]!.w).toBeCloseTo(0.3);
      expect(blurOp.areas[0]!.h).toBeCloseTo(0.1);
    }
    const pixOp = toObscureOperation([makeBox()], 'pixelate');
    expect(pixOp).toMatchObject({ op: 'obscure', mode: 'pixelate' });
    if (pixOp && pixOp.op === 'obscure') {
      expect(pixOp.areas[0]!.x).toBeCloseTo(0.1);
      expect(pixOp.areas[0]!.y).toBeCloseTo(0.2);
      expect(pixOp.areas[0]!.w).toBeCloseTo(0.3);
      expect(pixOp.areas[0]!.h).toBeCloseTo(0.1);
    }
  });

  it('shows the one-time notice only while hidden parts remain and it has not been dismissed', () => {
    expect(shouldShowOriginalNotice(false, true)).toBe(true);
    expect(shouldShowOriginalNotice(true, true)).toBe(false);
    expect(shouldShowOriginalNotice(false, false)).toBe(false);
    expect(shouldShowOriginalNotice(true, false)).toBe(false);
  });
});

describe('verifyCoveredPixels', () => {
  it('passes when every pixel inside the box matches the solid RGB colour at full opacity', () => {
    const rgba = solidBuffer(10, 10, [255, 255, 255]);
    for (let y = 2; y < 5; y++) {
      for (let x = 1; x < 4; x++) {
        const i = (y * 10 + x) * 4;
        rgba[i] = 0;
        rgba[i + 1] = 0;
        rgba[i + 2] = 0;
        rgba[i + 3] = 255;
      }
    }
    expect(verifyCoveredPixels(rgba, 10, 10, { x: 0.1, y: 0.2, w: 0.3, h: 0.3 }, [0, 0, 0])).toBe(true);
  });

  it('catches even a single uncovered or semi-transparent pixel', () => {
    const rgba = solidBuffer(10, 10, [0, 0, 0], 255);
    rgba[(3 * 10 + 2) * 4] = 1;
    expect(verifyCoveredPixels(rgba, 10, 10, { x: 0.1, y: 0.2, w: 0.3, h: 0.3 }, [0, 0, 0])).toBe(false);

    const alphaLeak = solidBuffer(10, 10, [0, 0, 0], 255);
    alphaLeak[(3 * 10 + 2) * 4 + 3] = 254;
    expect(verifyCoveredPixels(alphaLeak, 10, 10, { x: 0.1, y: 0.2, w: 0.3, h: 0.3 }, [0, 0, 0])).toBe(false);
  });

  it('rejects empty boxes or undersized buffers', () => {
    expect(verifyCoveredPixels(new Uint8Array(16), 2, 2, { x: 0, y: 0, w: 0, h: 1 }, [0, 0, 0])).toBe(false);
    expect(verifyCoveredPixels(new Uint8Array(8), 2, 2, { x: 0, y: 0, w: 1, h: 1 }, [0, 0, 0])).toBe(false);
  });
});

describe('RedactPanel', () => {
  it('defaults to solid cover, emits scan and mode updates, and warns when using blur', async () => {
    const wrapper = mount(RedactPanel, {
      props: {
        boxes: [],
      },
    });

    const radios = wrapper.findAll('[role="radio"]');
    expect(radios).toHaveLength(3);
    expect(radios[0]!.text()).toBe('Solid');
    expect(radios[0]!.attributes('aria-checked')).toBe('true');

    expect(radios[2]!.text()).toBe('Blur');
    await radios[2]!.trigger('click');
    expect(wrapper.emitted('update:mode')?.[0]).toEqual(['blur']);

    await wrapper.get('.scan-btn').trigger('click');
    expect(wrapper.emitted('scan')).toHaveLength(1);
    expect(wrapper.text()).toContain('Some private details can be missed, so review every box yourself');

    await wrapper.setProps({ mode: 'blur' });
    expect(wrapper.text()).toContain('Use Solid for private data');
  });

  it('lists generic suggestion labels only and toggles boxes by id', async () => {
    const secret = 'secret@example.com';
    const wrapper = mount(RedactPanel, {
      props: {
        boxes: [
          makeBox({ id: 'email-1', kind: 'email', label: secret, selected: true }),
          makeBox({ id: 'key-1', kind: 'key', label: 'Key or token', selected: false }),
        ],
      },
    });

    expect(wrapper.text()).not.toContain(secret);
    expect(wrapper.text()).toContain('Email address');
    expect(wrapper.text()).toContain('Key or token');

    const checkboxes = wrapper.findAll('input[type="checkbox"]');
    expect((checkboxes[0]!.element as HTMLInputElement).checked).toBe(true);
    expect((checkboxes[1]!.element as HTMLInputElement).checked).toBe(false);

    await checkboxes[1]!.trigger('change');
    expect(wrapper.emitted('toggle-box')?.[0]).toEqual(['key-1']);
  });

  it('shows the one-time notice with inline confirmation instead of window.confirm', async () => {
    const confirmSpy = vi.fn(() => true);
    const prevConfirm = (window as { confirm?: typeof window.confirm }).confirm;
    (window as { confirm?: typeof window.confirm }).confirm = confirmSpy;
    try {
      const wrapper = mount(RedactPanel, {
        props: {
          boxes: [makeBox({ selected: true })],
          noticeDismissed: false,
          canRemovePermanently: true,
        },
      });

      expect(wrapper.text()).toContain('original stays in your private library');

      await wrapper.get('.danger-outline').trigger('click');
      expect(confirmSpy).not.toHaveBeenCalled();
      expect(wrapper.emitted('remove-permanently')).toBeUndefined();
      expect(wrapper.find('[role="alertdialog"]').exists()).toBe(true);

      const cancelBtn = wrapper.findAll('[role="alertdialog"] button').find((b) => b.text() === 'Cancel')!;
      await cancelBtn.trigger('click');
      expect(wrapper.find('[role="alertdialog"]').exists()).toBe(false);
      expect(wrapper.emitted('remove-permanently')).toBeUndefined();

      await wrapper.get('.danger-outline').trigger('click');
      await wrapper.get('.danger-fill').trigger('click');
      expect(wrapper.emitted('remove-permanently')).toHaveLength(1);

      const dismissBtn = wrapper.findAll('.notice-actions button').find((b) => b.text() === 'Got it')!;
      await dismissBtn.trigger('click');
      expect(wrapper.emitted('dismiss-notice')).toHaveLength(1);

      await wrapper.setProps({ noticeDismissed: true });
      expect(wrapper.find('.original-notice').exists()).toBe(false);
    } finally {
      (window as { confirm?: typeof window.confirm }).confirm = prevConfirm;
    }
  });
});
