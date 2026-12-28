// Fail a pull request before merge when GitHub's squash subject would exceed the repository limit.
import assert from 'node:assert/strict';
import { pathToFileURL } from 'node:url';
import { squashFits, squashSubject } from './automation-policy.mjs';

export function checkPullRequestTitle(title, number) {
  const parsed = Number(number);
  assert(squashFits(title, parsed), 'Pull request title plus " (#' + parsed + ')" must stay within 72 characters');
  return squashSubject(title, parsed);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const title = process.env.PR_TITLE ?? process.argv[2];
  const number = process.env.PR_NUMBER ?? process.argv[3];
  const subject = checkPullRequestTitle(title, Number(number));
  console.log(subject);
}
