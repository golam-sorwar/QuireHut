import { it, expect } from 'vitest';
import { projectCovers, rememberMethods } from '@/components/devtools/api/covers';
it('previews API projects with verbs only, never hostnames, bodies or credentials', () => {
  const rows = Array(8).fill({ method: 'GET', address: 'https://example.test/SECRET', body: 'SECRET' });
  rememberMethods('Demo', rows);
  expect(projectCovers.get('Demo')).toEqual(['GET', 'GET', 'GET', 'GET']);
  expect(JSON.stringify([...projectCovers])).not.toContain('SECRET');
  rememberMethods('Other', [{ method: 'SECRET' }]);
  expect(projectCovers.get('Other')).toEqual(['HTTP']);
});
