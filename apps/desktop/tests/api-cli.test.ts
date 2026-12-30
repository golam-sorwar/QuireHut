import { expect, it } from 'vitest';
import { evaluate } from '@/components/devtools/api/checks';
import cases from '../../../crates/cli/tests/api-checks.json';

it.each(cases)('agrees with the local command on $kind $field $value for $body', ({ body, kind, field, value, ok, captured }) => {
  const headers: [string, string][] = [
    ['x-test', 'first'],
    ['x-test', 'second'],
  ];
  const reply = { status: 200, elapsed: 12, headers, body, bytes: new TextEncoder().encode(body).length };
  const result = evaluate(reply, [{ kind, field, value }]);
  expect(result.results[0]?.ok).toBe(ok);
  expect([...result.captured]).toEqual(captured === undefined ? [] : [[value, captured]]);
});
