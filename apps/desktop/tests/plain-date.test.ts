import { describe, expect, it } from 'vitest';
import { plainDate } from '@/notes/plainDate';

// A Wednesday, a little after ten in the morning.
const now = new Date(2026, 4, 20, 10, 5);
const read = (s: string) => {
  const { title, date, time, repeat } = plainDate(s, now);
  return [title, date, time, repeat].filter((x) => x && x !== 'once').join(' | ');
};
describe('dates in plain words', () => {
  it('shows a priority and the real last day of the month, including leap years', () => {
    expect(plainDate('Pay fees end of month at 9 !high', new Date(2024, 1, 1))).toMatchObject({
      title: 'Pay fees',
      priority: 'high',
      date: '2024-02-29',
      time: '09:00',
      repeat: 'once',
    });
    expect(plainDate('Review month-end low priority', now)).toMatchObject({
      title: 'Review',
      priority: 'low',
      date: '2026-05-31',
    });
    expect(plainDate('Review every month-end low priority', new Date(2024, 1, 1))).toMatchObject({
      title: 'Review',
      date: '2024-02-29',
      anchor: 31,
      repeat: 'monthly',
      priority: 'low',
    });
  });
  it('takes a supported interval with its time, leaving unsupported rhythms entirely alone', () => {
    expect(plainDate('Review every 2 months at 9', now)).toMatchObject({
      title: 'Review',
      date: '2026-05-21',
      time: '09:00',
      repeat: 'monthly',
      interval: 2,
    });
    expect(plainDate('Call #work tomorrow every other week !high', now)).toMatchObject({
      title: 'Call #work',
      date: '2026-05-21',
      repeat: 'weekly',
      interval: 2,
      priority: 'high',
    });
    for (const text of [
      'Review every 2 hours at 9',
      'Review every 0 weeks tomorrow',
      'Review every 1000 days at 8',
      'Review every 2 weeks until May 8',
      'Review every 2 days except Friday',
    ])
      expect(plainDate(text, now)).toEqual({ title: text, date: '', time: '', repeat: 'once' });
  });
  it.each([
    ['Call Aoife tomorrow at 3, every week', 'Call Aoife | 2026-05-21 | 15:00 | weekly'],
    ['Tomorrow at 9 call Aoife', 'call Aoife | 2026-05-21 | 09:00'],
    ['Pay rent every month', 'Pay rent | 2026-05-20 | monthly'],
    ['Water plants every Monday at 8:30', 'Water plants | 2026-05-25 | 08:30 | weekly'],
    ['Stand up every weekday at 9', 'Stand up | 2026-05-21 | 09:00 | weekdays'],
    ['Pills every evening', 'Pills | 2026-05-20 | 19:00 | daily'],
    ['Dentist on 12 June at 2:15 pm', 'Dentist | 2026-06-12 | 14:15'],
    ['Dentist June 12th, 2027', 'Dentist | 2027-06-12'],
    ['Birthday 3 March', 'Birthday | 2027-03-03'],
    ['Report on Wednesday', 'Report | 2026-05-27'],
    ['Report next fri 11am', 'Report | 2026-05-22 | 11:00'],
    ['Leave at 07:10', 'Leave | 2026-05-21 | 07:10'],
    ['Leave at 17:10', 'Leave | 2026-05-20 | 17:10'],
    ['Look in 20 minutes', 'Look | 2026-05-20 | 10:25'],
    ['Return books in two weeks', 'Return books | 2026-06-03'],
    ['Film tonight', 'Film | 2026-05-20 | 20:00'],
    ['Meet at noon tomorrow', 'Meet | 2026-05-21 | 12:00'],
    ['Send 2026-07-01 18:00 the form', 'Send the form | 2026-07-01 | 18:00'],
    ['Buy milk, tomorrow, and bread', 'Buy milk, and bread | 2026-05-21'],
    ['Film tonight at 9', 'Film | 2026-05-20 | 21:00'],
    ['Film at 8 tonight', 'Film | 2026-05-20 | 20:00'],
    ['Film tonight at 11:30', 'Film | 2026-05-20 | 23:30'],
    ['Film tonight at 21:15', 'Film | 2026-05-20 | 21:15'],
    ['Film tonight at 9 with Ana', 'Film with Ana | 2026-05-20 | 21:00'],
    ['Film tonight at 7 am', 'Film | 2026-05-20 | 07:00'],
    ['Train tonight at 12', 'Train | 2026-05-21 | 00:00'],
    ['Train tonight at midnight', 'Train | 2026-05-21 | 00:00'],
    ['Train today at midnight', 'Train | 2026-05-21 | 00:00'],
    ['Train tonight at 1', 'Train | 2026-05-21 | 01:00'],
    ['Train tonight at 00:20', 'Train | 2026-05-21 | 00:20'],
    ['Meet tomorrow morning at 7', 'Meet | 2026-05-21 | 07:00'],
    ['Breakfast tomorrow morning at 6', 'Breakfast | 2026-05-21 | 06:00'],
    ['Meet at 7 tomorrow morning', 'Meet | 2026-05-21 | 07:00'],
    ['Meet tomorrow at 7', 'Meet | 2026-05-21 | 19:00'],
    ['Meet tomorrow morning', 'Meet | 2026-05-21 | 09:00'],
    ['Lunch tomorrow at 12', 'Lunch | 2026-05-21 | 12:00'],
    ['Lunch tomorrow at noon', 'Lunch | 2026-05-21 | 12:00'],
    ['Lunch tomorrow afternoon at 12:30', 'Lunch | 2026-05-21 | 12:30'],
    ['Walk tomorrow afternoon at 4', 'Walk | 2026-05-21 | 16:00'],
    ['Walk this afternoon at 14:30', 'Walk | 2026-05-20 | 14:30'],
    ['Dinner friday evening at 8', 'Dinner | 2026-05-22 | 20:00'],
    ['Dinner friday night at 9:30', 'Dinner | 2026-05-22 | 21:30'],
    ['Dinner friday night at 12', 'Dinner | 2026-05-23 | 00:00'],
    ['Pills every evening at 8', 'Pills | 2026-05-20 | 20:00 | daily'],
    ['Pills every morning at 7', 'Pills | 2026-05-21 | 07:00 | daily'],
    ['Leave tomorrow at 7 in the morning', 'Leave | 2026-05-21 | 07:00'],
    ['Leave tomorrow at 19:05', 'Leave | 2026-05-21 | 19:05'],
    ['Leave tomorrow at 0:30', 'Leave | 2026-05-21 | 00:30'],
  ])('understands "%s"', (text, want) => expect(read(text)).toBe(want));
  it.each([
    'Read today’s paper',
    'Look at 3 houses',
    'Ask May about 4 chairs',
    'Fix 12.5 and 3/4',
    'Sort sat images',
    'Visit example.com/today',
    'Email a@b.example at once',
    'Version 10:99',
    '31 February',
    'Water every other Monday',
    'Read in the morning',
  ])('leaves "%s" alone', (text) => {
    const found = plainDate(text, now);
    expect(found.title).toBe(text);
    expect(found.time).toBe('');
  });
  it('keeps the words when nothing but a day was written', () => {
    expect(read('tomorrow')).toBe('tomorrow | 2026-05-21');
    expect(plainDate('', now)).toEqual({ title: '', date: '', time: '', repeat: 'once' });
  });
  it('stays fast and safe with strange input', () => {
    const start = performance.now();
    for (const s of ['at '.repeat(5000), 'every '.repeat(5000), '1 '.repeat(5000), '\u0001 tomorrow', '99 May at 99'])
      expect(typeof plainDate(s, now).title).toBe('string');
    expect(performance.now() - start).toBeLessThan(1000);
  });
});
