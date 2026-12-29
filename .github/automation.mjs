// Actions variables are fixed at queue time. A disabled workflow must also stop work already waiting to write.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';

export function requireActive(name, workflow) {
  assert(
    workflow?.path === '.github/workflows/' + name + '.yml' && workflow.state === 'active',
    'Cannot confirm that ' + name + '.yml is enabled. Check GitHub Actions before continuing.',
  );
}

// Both manually initiated and controller-driven releases pass here before a draft or public write.
export function checkRelease(controller, get) {
  if (controller) requireActive('prepare-release', get('actions/workflows/prepare-release.yml'));
  requireActive('release', get('actions/workflows/release.yml'));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  checkRelease(process.env.CONTROLLER, (path) =>
    JSON.parse(execFileSync('gh', ['api', 'repos/golam-sorwar/QuireHut/' + path], { timeout: 30000, stdio: 'pipe' })),
  );
}
