import { describe, expect, it } from 'vitest';
import { videoChoices } from '../src/lib/media';

describe('video ready choices', () => {
  it('fills only existing convert-video fields', () => {
    const byId = Object.fromEntries(videoChoices.map((c) => [c.id, c]));
    expect(byId.cut?.values).toEqual({ preset: 'balanced' });
    expect(byId.send?.values).toEqual({ preset: 'messaging' });
    expect(byId.phone?.values).toEqual({ crop: 'portrait', preset: 'balanced' });
    expect(byId.square?.values).toEqual({ crop: 'square', preset: 'balanced' });
    expect(byId.sound?.values).toBe('audio');
    expect(byId.gif?.values).toEqual({ format: 'gif', preset: 'balanced' });
  });
});
