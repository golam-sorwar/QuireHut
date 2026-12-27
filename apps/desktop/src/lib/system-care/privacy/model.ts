import type { SystemCareSnapshot } from '../contract';

// Only these aggregate fields can appear in the local summary. Never spread a snapshot into a report.
export function retentionSummary(snapshot: SystemCareSnapshot) {
  const { keepRecents, keepUnsaved, recoveryCount, captureCount, unsavedCount, temporaryBytes, mailAutoStart } = snapshot;
  return { keepRecents, keepUnsaved, recoveryCount, captureCount, unsavedCount, temporaryBytes, mailAutoStart };
}

export const protection = {
  recovery: 'Keep recovery profiles, even in Downloads. They can hold the only copy of a sign-in or session.',
  draft: 'Finish transactions and save drafts in the app that owns them first.',
  capture: 'Review recordings and screenshots in Recent captures. A folder count cannot confirm a recording will play.',
};

export const sharingRisks = {
  label: {
    title: 'Generated Wi-Fi QR label',
    guidance: 'A masked password can still be encoded in the QR code. Keep the image and printed labels private.',
  },
  document: {
    title: 'Document or photo',
    guidance: 'Review author and location details. Use Check document for PDFs. Redact into a new copy and reopen it.',
  },
  provenance: {
    title: 'Downloaded file',
    guidance:
      'Security labels can record where a download came from. A copy can lose that protection. Keep the original and verify the labels separately.',
  },
  report: {
    title: 'Log or support report',
    guidance:
      'Use a made-up example. Check the entire export for names, paths, account details and private text, including rows outside the preview.',
  },
  image: {
    title: 'Image or recording',
    guidance:
      'Check every frame and audio track for private details. A preview can miss a notification, a code or a spoken name.',
  },
} as const;

// Only fixed choices are collected. A site address, a profile name or a credential is never needed.
const time = { hour: 'Last hour', all: 'All time' };
const storage = { cache: 'Cached files', cookies: 'Cookies', offline: 'Offline data' };
export const targetFields = {
  browser: {
    label: 'Browser',
    choices: {
      Chrome: 'Chrome',
      Edge: 'Edge',
      Firefox: 'Firefox',
      Safari: 'Safari',
      Brave: 'Brave',
      Chromium: 'Chromium',
      Opera: 'Opera',
      Vivaldi: 'Vivaldi',
      DuckDuckGo: 'DuckDuckGo',
      other: 'Other browser',
    },
  },
  profile: {
    label: 'Profile',
    choices: { personal: 'Personal', work: 'Work', recovery: 'Recovery profile' },
  },
  container: {
    label: 'Container',
    choices: { none: 'No container', personal: 'Personal', work: 'Work' },
  },
  location: {
    label: 'Where it happens',
    choices: { tab: 'Browser tab', private: 'Private window', app: 'Separate web app' },
  },
  problem: {
    label: 'Problem',
    choices: { cache: 'Stale page', cookies: 'Sign-in loop', offline: 'Offline data error' },
  },
  period: { label: 'Time requested', choices: time },
};

export const ownerFields = {
  boundary: {
    label: 'Window and profile',
    choices: {
      exact: 'Only my selection',
      windows: 'Other windows too',
      containers: 'All containers',
      profiles: 'Other profiles too',
    },
  },
  hosts: {
    label: 'Sites affected',
    choices: { one: 'Only this host', related: 'Related hosts too', all: 'All sites' },
  },
  category: { label: 'Data affected', choices: { ...storage, mixed: 'Multiple types' } },
  range: { label: 'Time covered', choices: time },
  sync: { label: 'Sync impact', choices: { local: 'This device only', shared: 'Other devices too' } },
  drafts: { label: 'Work in progress', choices: { saved: 'Saved or none', open: 'Unfinished work' } },
};

type Fields = typeof targetFields & typeof ownerFields;
export type SiteChoices = { [K in keyof Fields]: keyof Fields[K]['choices'] | '' };

const suggestions = {
  cache: 'Try reloading the page first. Losing cached files may slow the next visit.',
  cookies: 'Check the site’s sign-in settings first. Clearing cookies can sign you out and cannot revoke remote sessions.',
  offline: 'Save a separate copy first. Clearing offline data may permanently remove local projects.',
};

export function browserGuide(choice: SiteChoices) {
  if (choice.location === 'app') return 'Check the web app’s own storage controls before changing the browser.';
  if (choice.profile === 'recovery') return protection.recovery;
  switch (choice.browser) {
    case 'Chrome':
    case 'Chromium':
      return 'Review data for this site in the current profile. Account history and downloaded files are separate.';
    case 'Edge':
      return 'Check sync and work policies. Account data may also be stored outside the browser.';
    case 'Firefox':
      return 'Check the container and site data settings. Forget About This Site can also clear saved passwords and exceptions.';
    case 'Safari':
      return 'Passwords and AutoFill can be shared across profiles. History may sync through iCloud.';
    case 'Brave':
      return 'Check whether this site already forgets data after its last tab closes.';
    case 'Opera':
      return 'Check what is already cleared when you close the browser.';
    case 'Vivaldi':
      return 'Review the selected time range. A single history entry may be enough.';
    case 'DuckDuckGo':
      return 'Check the protected sites list before clearing anything.';
    default:
      return 'Check the site controls in the profile you want to change.';
  }
}

export function compareSiteScope(choice: SiteChoices, keepSignIn = false) {
  const reasons: string[] = [];
  const { browser, profile, location, boundary, hosts, period, range, category, problem, sync, drafts } = choice;
  const fields = { ...targetFields, ...ownerFields };
  const missing = (Object.keys(fields) as (keyof Fields)[]).filter(
    (field) => !Object.hasOwn(fields[field].choices, choice[field]),
  );
  if (keepSignIn && (problem === 'cookies' || problem === 'offline' || (category && category !== 'cache')))
    reasons.push('Keep this sign-in. Clearing cookies or site data can end a session.');
  if (location === 'app') reasons.push('Use the web app’s own controls. Its storage is separate from the browser.');
  if (profile === 'recovery') reasons.push(protection.recovery);
  if (boundary === 'windows') reasons.push('The control could reach a different window. Keep private sessions separate.');
  if (boundary === 'profiles') reasons.push('Other profiles are protected. Keep work and personal sessions separate.');
  if (boundary === 'containers') reasons.push('Other containers are protected. Their sessions could be lost.');
  if (hosts === 'related' || hosts === 'all')
    reasons.push('This would reach other sites. Protect related hosts that may share a sign-in.');
  if (problem && Object.hasOwn(storage, problem) && category && problem !== category)
    reasons.push(`The control does not isolate ${storage[problem].toLowerCase()}. Other data could be lost.`);
  if (period && range && period !== range)
    reasons.push(
      period === 'hour' ? 'All time includes data older than the last hour.' : 'The last hour covers only part of the request.',
    );
  if (sync === 'shared') reasons.push('Sync could affect other devices. Limit this review to one device.');
  if (drafts === 'open') reasons.push(protection.draft);
  if (missing.length === 1) reasons.push(`${fields[missing[0]!].label} is unknown. Check this first.`);
  else if (missing.length)
    reasons.push('Confirm every choice above. If you cannot narrow the scope, leave the site data in place.');
  return {
    blocked: reasons.length > 0,
    reasons,
    suggestion: problem ? suggestions[problem] : 'Choose the problem to find the smallest useful change.',
    owner: browser && browser !== 'other' && Object.hasOwn(targetFields.browser.choices, browser) ? browser : 'your browser',
  };
}

type Retention = ReturnType<typeof retentionSummary>;
export const retainedLabels: Record<keyof Retention, string> = {
  keepRecents: 'Recent files',
  keepUnsaved: 'Keep unfinished work',
  recoveryCount: 'Recovery records',
  captureCount: 'Capture folders',
  unsavedCount: 'Unsaved documents',
  temporaryBytes: 'Temporary workspace',
  mailAutoStart: 'Mail projects set to start automatically',
};

/** An unavailable count cannot prove that anything was removed. */
export function compareRetention(first: Retention, latest: Retention) {
  return (Object.keys(retainedLabels) as (keyof Retention)[]).flatMap((key) => {
    const earlier = first[key],
      now = latest[key];
    if (earlier === now) return [];
    return [{ key, label: retainedLabels[key], earlier, now, uncertain: earlier === null || now === null }];
  });
}

export const sharingChecks = [
  'I checked the exact copy, recording or window the recipient will see.',
  'I checked visible names, notifications, previews, hidden details and the clipboard.',
  'I confirmed the recipient and whether the destination syncs or shares copies.',
];

export const accessChecks = {
  camera: {
    title: 'Camera and microphone',
    advice:
      'Check the site permission, the browser’s system access and the recording indicator separately. Save ongoing work before ending a meeting or capture.',
  },
  screen: {
    title: 'Screen sharing',
    advice:
      'Check the selected window, display and sound source in your sharing control. Close personal tabs and pause notification previews before presenting.',
  },
  files: {
    title: 'Files and folders',
    advice:
      'Compare access to a single file with access to a folder. Removing permission cannot recover copies an app already made.',
  },
  extensions: {
    title: 'Browser extensions',
    advice:
      'Review the publisher, site access and permission to run in private windows. Check with the owner before changing a managed or accessibility extension.',
  },
  clipboard: {
    title: 'Clipboard',
    advice:
      'Check the current clipboard, pinned items, clipboard history and sync separately. A replacement may leave earlier copies on this or another device.',
  },
} as const;
