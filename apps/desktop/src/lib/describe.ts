/** Plain words for the steps of a recipe. */
import type { Operation } from '@/bindings/Operation';
import { bytes } from './format';
const names: Partial<Record<Operation['op'], string>> = {
  orient: 'Turn upright',
  'pick-page': 'Use another page of the file',
  'picture-overlay': 'Add a picture over or behind',
  'straighten-page': 'Straighten the photographed page',
  'clean-page': 'Clean up the scan',
  'tidy-page': 'Put a scanned page in order',
  'shape-overlay': 'Draw a shape',
  'form-data': 'Export form answers',
  'sign-pdf': 'Sign with a certificate',
  'archive-pdf': 'Create archive PDF (PDF/A)',
  'ocr-data': 'Export text and positions',
  'stamp-image': 'Add image watermark',
  'print-sheets': 'Lay out for printing',
  'export-comments': 'Export comments',
  'import-comments': 'Add comments from a file',
  'compare-report': 'Report differences',
  'access-report': 'List reading problems',
  'add-tags': 'Make a reading structure',
  'fix-tag': 'Correct the reading structure',
  'add-contents': 'Add a contents page',
  'set-destination': 'Name a place',
  'set-page-box': 'Set a page box',
  translate: 'Translate',
  'find-passages': 'Find related passages',
  restore: 'Enlarge or clean with a local model',
  'n-up': 'Pages per sheet',
  density: 'Set print resolution',
  obscure: 'Hide areas',
  flip: 'Mirror',
  canvas: 'Set canvas',
  'extract-images': 'Extract original pictures from PDF',
  assemble: 'Merge PDFs',
  'pdf-to-text': 'PDF to text',
  'pdf-to-docx': 'PDF to Word',
  'pdf-to-xlsx': 'PDF to Excel',
  'pdf-to-csv': 'PDF to CSV',
  'pdf-to-pptx': 'PDF to PowerPoint',
  'pdf-to-html': 'PDF to web page',
  'pdf-to-markdown': 'PDF to Markdown',
  'office-to-pdf': 'Convert to PDF',
  'markup-to-pdf': 'Convert to PDF',
  'publish-markdown': 'Convert Markdown',
  'grayscale-pdf': 'PDF to greyscale',
  sanitise: 'Clean before sharing',
  'fill-from-data': 'Fill forms from a spreadsheet',
  'order-fields': 'Order the fields',
  'repair-pdf': 'Repair PDF',
  ocr: 'Recognise text',
  flatten: 'Make fields and comments permanent',
  unlock: 'Remove a PDF password',
  protect: 'Add a PDF password',
  split: 'Split PDF',
  'pdf-info': 'PDF title and details',
};
/** A limit one byte short of a round size was asked for as “below”. */
const limit = (n: number) => ((n + 1) % 1000 === 0 ? `below ${bytes(n + 1)}` : `to at most ${bytes(n)}`);
const languageOf = (code: string): string => {
  try {
    return new Intl.DisplayNames(['en'], { type: 'language' }).of(code.split('_')[0]!) ?? code;
  } catch {
    return code;
  }
};
export const formatName: Record<string, string> = {
  jpeg: 'JPG',
  png: 'PNG',
  webp: 'WebP',
  avif: 'AVIF',
  tiff: 'TIFF',
  bmp: 'BMP',
  gif: 'GIF',
  ico: 'ICO',
};
export function describe(o: Operation): string {
  switch (o.op) {
    case 'resize':
      return o.percent
        ? `Resize to ${o.percent}%`
        : o.longest
          ? `Longest side ${o.longest} px`
          : o.width && o.height
            ? `Resize to ${o.width} × ${o.height} px`
            : `Resize to ${o.width ? `${o.width} px wide` : `${o.height} px high`}`;
    case 'encode':
      return `Save as ${formatName[o.format] ?? o.format}${o.lossless ? ', lossless' : o.maxBytes ? `, ${limit(o.maxBytes)}` : o.quality ? `, quality ${o.quality}` : ''}`;
    case 'rotate':
      return `Rotate ${o.degrees}°`;
    case 'adjust':
      return 'Adjust light and colour';
    case 'text-overlay':
      return `Add “${o.text}”`;
    case 'metadata':
      return o.policy === 'preserve'
        ? 'Keep photo details'
        : o.policy === 'keep-date'
          ? 'Keep only the capture date'
          : 'Remove personal details';
    case 'compress-pdf':
      if (o.preset === 'reconstruct') return 'Rebuild pages as images (removes searchable text and links)';
      return o.maxBytes
        ? `Compress ${limit(o.maxBytes)}`
        : `Compress for ${{ print: 'printing', screen: 'screens', smallest: 'smallest size', lossless: 'no quality loss', high: 'high quality', email: 'email', scan: 'scanned pages' }[o.preset]}`;
    case 'render-pages':
      return `Pages to ${formatName[o.format] ?? o.format}, ${o.dpi} DPI`;
    case 'keep-pages':
      return `Keep pages ${o.pages}`;
    case 'delete-pages':
      return `Delete PDF pages ${o.pages}`;
    case 'rotate-pages':
      return o.pages === 'all' ? `Turn every page ${o.degrees}°` : `Turn pages ${o.pages} by ${o.degrees}°`;
    case 'crop-to-ratio':
      return `Crop to the shape ${o.width} to ${o.height}`;
    case 'ocr':
      return `Recognise text in ${o.languages.map(languageOf).join(' and ')}`;
    case 'stamp':
      return `Add “${o.text}”`;
    default: {
      const n = names[o.op] ?? o.op.replaceAll('-', ' ');
      return n.charAt(0).toUpperCase() + n.slice(1);
    }
  }
}
