import type { MenuEntry } from '@/components/work/action';
import { label as keys } from '@/lib/shortcuts';
import { headingSize, type Appearance } from './layout';
import type { Block } from './review';

export const fonts = ['Arial', 'Calibri', 'Cambria', 'Courier New', 'Georgia', 'Inter', 'Times New Roman', 'Verdana'];
/** Word knows its highlight colours by name. */
export const shades = [
  ['yellow', 'Yellow', '#ffff00'],
  ['green', 'Green', '#00ff00'],
  ['cyan', 'Cyan', '#00ffff'],
  ['magenta', 'Magenta', '#ff00ff'],
  ['lightGray', 'Light grey', '#c0c0c0'],
] as const;
export const textStyles = [
  ['bold', 'Bold', 'Mod+B'],
  ['italic', 'Italic', 'Mod+I'],
  ['underline', 'Underline', 'Mod+U'],
] as const;
/** The steps of the indent buttons: half an inch, as in Word. */
export const STEP = 720;
export interface Formatting {
  block: Block;
  disabled: boolean;
  /** For the selected words, or the paragraph. */
  apply: (look: Appearance) => void;
  /** The heading it becomes. 0 is normal text. */
  change: (level: number) => void;
}
export const lookOf = (f: Formatting): Appearance => f.block.format ?? {};

export const styleItems = (f: Formatting): MenuEntry[] =>
  [0, 1, 2, 3, 4, 5, 6].map((level) => ({
    label: level ? 'Heading ' + level : 'Normal',
    disabled: f.disabled,
    checked: (f.block.heading ?? 0) === level,
    look: level ? 'font-weight:600;font-size:' + Math.max(13, headingSize(level)) + 'px' : undefined,
    run: () => f.change(level),
  }));
const on = (f: Formatting, label: string, look: Appearance): MenuEntry => {
  const [key, value] = Object.entries(look)[0] as [keyof Appearance, never];
  const checked = lookOf(f)[key] === value;
  return { label, disabled: f.disabled, checked, run: () => f.apply({ [key]: checked ? undefined : value }) };
};
export const textItems = (f: Formatting): MenuEntry[] => [
  ...textStyles.map(([key, label, combo]) => ({
    label,
    icon: key,
    keys: keys(combo),
    disabled: f.disabled,
    checked: !!lookOf(f)[key],
    run: () => f.apply({ [key]: !lookOf(f)[key] }),
  })),
  on(f, 'Strikethrough', { strike: true }),
  on(f, 'Superscript', { position: 'superscript' }),
  on(f, 'Subscript', { position: 'subscript' }),
];
const gap = (f: Formatting, key: 'before' | 'after'): MenuEntry[] =>
  [undefined, 0, 6, 12, 18, 24].map((points) => ({
    label: points === undefined ? 'From the style' : points ? points + ' pt' : 'None',
    disabled: f.disabled,
    checked: lookOf(f)[key] === (points === undefined ? undefined : points * 20),
    run: () => f.apply({ [key]: points === undefined ? undefined : points * 20 }),
  }));
export const gapItems = (f: Formatting): MenuEntry[] => [
  { label: 'Space before', disabled: f.disabled, divide: true, items: gap(f, 'before') },
  { label: 'Space after', disabled: f.disabled, items: gap(f, 'after') },
];
export const alignItems = (f: Formatting): MenuEntry[] =>
  (
    [
      ['left', 'Left', 'align-left'],
      ['center', 'Centre', 'align-centre'],
      ['right', 'Right', 'align-right'],
      ['both', 'Justified', 'align-justify'],
    ] as const
  ).map(([align, label, icon]) => ({
    label,
    icon,
    disabled: f.disabled,
    checked: lookOf(f).align === align,
    run: () => f.apply({ align: lookOf(f).align === align ? undefined : align }),
  }));
export const spacingItems = (f: Formatting): MenuEntry[] =>
  (
    [
      [undefined, 'From the style'],
      [240, 'Single'],
      [276, '1.15'],
      [360, '1.5'],
      [480, 'Double'],
    ] as const
  ).map(([spacing, label]) => ({
    label,
    disabled: f.disabled,
    checked: (lookOf(f).spacing || undefined) === spacing,
    run: () => f.apply({ spacing }),
  }));
export const highlightItems = (f: Formatting): MenuEntry[] => [
  { label: 'No highlight', disabled: f.disabled, checked: !marked(f), run: () => f.apply({ highlight: undefined }) },
  ...shades.map(([highlight, label]) => ({
    label,
    disabled: f.disabled,
    checked: lookOf(f).highlight === highlight,
    run: () => f.apply({ highlight }),
  })),
];
export const marked = (f: Formatting): boolean => !!lookOf(f).highlight && lookOf(f).highlight !== 'none';
