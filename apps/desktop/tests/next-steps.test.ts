import { describe, expect, it } from 'vitest';
import { nextSteps } from '@/lib/nextSteps';
import { toolById } from '@/lib/tools';

describe('next steps', () => {
  it('only offers actions for the selected output and an existing tool', () => {
    for (const [source, name, labels] of [
      ['merge', 'combined.pdf', ['Open', 'Compress', 'Protect']],
      ['split', 'part.pdf', ['Open', 'Compress', 'Protect']],
      ['office-to-pdf', 'report.pdf', ['Open', 'Compress', 'Sign']],
      ['scan', 'scan.pdf', ['Open and read', 'Compress']],
      ['ocr', 'scan.txt', []],
      ['tables', 'ledger.xlsx', ['Open in Spreadsheet Studio', 'Compare']],
      ['pdf-to-excel', 'ledger.xlsx', ['Open in Spreadsheet Studio', 'Compare']],
      ['pdf-to-csv', 'ledger.csv', ['Open in Spreadsheet Studio', 'Compare']],
      ['tables', 'ledger.json', []],
      ['picture', 'new.png', ['Open', 'Compress', 'Put in a PDF']],
      ['picture', 'new.mp4', []],
      ['other', 'new.pdf', []],
    ] as const) {
      const steps = nextSteps(source, name);
      expect(steps.map((s) => s.label)).toEqual(labels);
      expect(steps.length).toBeLessThanOrEqual(3);
      for (const s of steps) if (s.tool) expect(toolById(s.tool)).toBeDefined();
    }
  });
});
