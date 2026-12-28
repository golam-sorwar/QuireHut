import { shallowReactive } from 'vue';

export interface NextStep {
  label: string;
  tool?: string;
  compare?: boolean;
}

// Return links disappear with the destination tab and never go into settings.
export const returnTo = shallowReactive(new WeakMap<object, string>());

export function nextSteps(source: string, name: string): NextStep[] {
  const open = { label: 'Open' };
  const compress = { label: 'Compress', tool: 'compress-pdf' };
  if (['tables', 'pdf-to-excel', 'pdf-to-csv'].includes(source) && /\.(xlsx|csv|tsv)$/i.test(name))
    return [
      { label: 'Open in Spreadsheet Studio', tool: 'data-studio' },
      { label: 'Compare', tool: 'data-studio', compare: true },
    ];
  if (source === 'picture' && /\.(jpe?g|png|webp|avif|tiff?|bmp|gif)$/i.test(name))
    return [open, { label: 'Compress', tool: 'compress-image' }, { label: 'Put in a PDF', tool: 'images-to-pdf' }];
  if (!/\.pdf$/i.test(name)) return [];
  switch (source) {
    case 'merge':
    case 'split':
      return [open, compress, { label: 'Protect', tool: 'protect' }];
    case 'scan':
    case 'ocr':
      return [{ label: 'Open and read' }, compress];
    case 'office-to-pdf':
      return [open, compress, { label: 'Sign', tool: 'sign' }];
    default:
      return [];
  }
}
