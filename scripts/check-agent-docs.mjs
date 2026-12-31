// Keep assistant-specific files small and ensure every tool can find the canonical instructions.
import { lstatSync, readdirSync, readFileSync, readlinkSync } from 'node:fs';
import { strict as assert } from 'node:assert';

const read = (file) => readFileSync(new URL('../' + file, import.meta.url), 'utf8');
const guide = read('AGENTS.md');
for (const path of ['CONTRIBUTING.md', 'docs/architecture.md', 'scripts/test-cli.mjs', '.github/workflows/ci.yml']) {
  assert.ok(guide.includes(path), 'Missing guidance for ' + path);
  read(path);
}
for (const file of ['CLAUDE.md', 'GEMINI.md']) {
  assert.match(read(file), /^@(?:\.\/)?AGENTS\.md\s*$/m, file + ' must import AGENTS.md');
}
assert.ok(read('.github/copilot-instructions.md').includes('](../AGENTS.md)'));
assert.ok(read('CONTRIBUTING.md').includes('](AGENTS.md)'));
// Every tool finds the same skills: some look in .agents/skills, others in .claude/skills, which only links there.
const at = (path) => new URL('../' + path, import.meta.url);
const folders = (path) => readdirSync(at(path)).filter((name) => !name.startsWith('.')).sort();
const skills = folders('.agents/skills');
assert.deepEqual(folders('.claude/skills'), skills, 'Link every skill in .claude/skills to .agents/skills');
for (const name of skills) {
  const link = at('.claude/skills/' + name);
  // Windows without the right to make links gets a small file with the same words.
  const target = lstatSync(link).isSymbolicLink() ? readlinkSync(link) : readFileSync(link, 'utf8').trim();
  assert.equal(target.replaceAll('\\', '/').replace(/\/$/, ''), '../../.agents/skills/' + name, name + ' must only be a link');
  assert.match(read('.agents/skills/' + name + '/SKILL.md'), new RegExp(`^---\\nname: ${name}\\ndescription: \\S`), name);
  assert.ok(guide.includes('| `' + name + '` |'), 'AGENTS.md does not say when to read ' + name);
}
// The guide is read for every task. What only some tasks need belongs in a skill.
assert.ok(Buffer.byteLength(guide) <= 15_000, 'AGENTS.md is longer than 15,000 bytes. Move a part into a skill.');
console.log('Shared agent guide and entry points verified.');
