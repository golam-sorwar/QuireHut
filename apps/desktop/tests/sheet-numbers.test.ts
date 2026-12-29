import { describe, expect, it } from 'vitest';
import {
  kept,
  plainBlock,
  readNumbers,
  readTyped,
  showCell,
  showNumber,
  usual,
  written,
  type Numbers,
} from '@/spreadsheet/numbers';
import { typed } from '@/spreadsheet/edit';

const comma: Numbers = { decimal: ',', group: '.', dates: 'd.m.y' };
const number = (value: string) => ({ kind: 'number', value });
const text = (value: string) => ({ kind: 'text', value });
describe('numbers of one file', () => {
  it('stores what a decimal comma means and nothing else', () => {
    expect(readTyped('1.234,56', true, comma)).toEqual(number('1234.56'));
    expect(readTyped('1234,56', true, comma)).toEqual(number('1234.56'));
    expect(readTyped('-0,5', true, comma)).toEqual(number('-0.5'));
    expect(readTyped('1.234', true, comma)).toEqual(number('1234'));
    expect(readTyped('1.234.567', true, comma)).toEqual(number('1234567'));
  });
  it('leaves a text alone when it is no number in this form', () => {
    for (const t of ['1.5', '1,234.56', '12.34', '1.2345', '0.123', '007', '1,', ',5', '1,2,3', '1 234', '1234567890123,456'])
      expect(readTyped(t, true, comma), t).toEqual(text(t));
    expect(readTyped("'1,5", true, comma)).toEqual(text('1,5'));
  });
  it('reads spaces and apostrophes between thousands', () => {
    const space: Numbers = { decimal: ',', group: ' ', dates: 'ymd' };
    for (const t of ['1 234,5', '1\u00a0234,5', '1\u202f234,5']) expect(readTyped(t, true, space)).toEqual(number('1234.5'));
    expect(readTyped("1'234.5", true, { decimal: '.', group: "'", dates: 'ymd' })).toEqual(number('1234.5'));
    expect(readTyped('1.234', true, { decimal: ',', group: '', dates: 'ymd' })).toEqual(text('1.234'));
  });
  it('reads a date in the order of the file and never guesses a century', () => {
    expect(readTyped('3.4.2024', true, comma)).toEqual({ kind: 'date', value: '2024-04-03' });
    expect(readTyped('3/4/2024', true, { ...comma, dates: 'm/d/y' })).toEqual({ kind: 'date', value: '2024-03-04' });
    expect(readTyped('2024-04-03', true, comma)).toEqual({ kind: 'date', value: '2024-04-03' });
    for (const t of ['31.02.2024', '3.4.24', '13.13.2024']) expect(readTyped(t, true, comma), t).toEqual(text(t));
  });
  it('changes nothing about formulas, answers and files without a setting', () => {
    expect(readTyped('=A1*1.5', true, comma)).toEqual({ kind: 'formula', value: '=A1*1.5' });
    expect(readTyped('true', true, comma)).toEqual({ kind: 'boolean', value: 'TRUE' });
    expect(readTyped('', true, comma)).toEqual({ kind: 'clear', value: '' });
    for (const t of ['1.5', '1,5', '1,234.56', '2024-03-15', '3.4.2024'])
      expect(readTyped(t, true, usual)).toEqual(typed(t, true));
  });
  it('shows numbers and dates in the form in which they are typed', () => {
    expect(showCell('1,234.56', 'number', comma)).toBe('1.234,56');
    expect(showCell('€1,234.50', 'number', comma)).toBe('€1.234,50');
    expect(showCell('1,234.56', 'text', comma)).toBe('1,234.56');
    expect(showCell('2024-03-15 10:30', 'date', comma)).toBe('15.03.2024 10:30');
    expect(showCell('15-Mar-24', 'date', comma)).toBe('15-Mar-24');
    expect(showNumber(1234567.25, comma)).toBe('1.234.567,25');
    for (const raw of ['1234.56', '-0.5', '1234567'])
      expect(readTyped(showCell(raw, 'number', comma), true, comma)).toEqual(number(raw));
  });
  it('hands a large block on with a decimal point, or not at all', () => {
    expect(
      plainBlock(
        [
          ['1.234,5', 'a\tb'],
          ['=A1', 'x"y'],
        ],
        true,
        comma,
      ),
    ).toBe('1234.5\t"a\tb"\n=A1\t"x""y"');
    expect(() => plainBlock([['1.5']], false, comma)).toThrow('1.5');
  });
  it('turns a filter into the form of the workbook and back', () => {
    expect(kept('1.234,5', comma)).toBe('1234.5');
    expect(kept('Rome', comma)).toBe('Rome');
    for (const value of ['1.234', '-0.5', '1234567']) expect(kept(written(value, comma), comma)).toBe(value);
    expect(written('A 1.5', comma)).toBe('A 1.5');
  });
  it('shows a day with a part of it as the number that it is', () => {
    expect(readTyped(showCell('45366.5', 'date', comma), true, comma)).toEqual(number('45366.5'));
  });
  it('takes damaged settings for the usual form', () => {
    expect(readNumbers({ decimal: ',', group: ',', dates: 'x' })).toEqual({ decimal: ',', group: '.', dates: 'ymd' });
    expect(readNumbers(null)).toEqual(usual);
  });
});
