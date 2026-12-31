#!/usr/bin/env node
// Draws the release card of the README and counts installer downloads.
// Usage: node scripts/readme-card.mjs <folder>, with GH_TOKEN set for a higher limit.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const REPO = 'golam-sorwar/QuireHut';
// A small number says little about an app, so the card waits for this many.
export const SHOW_FROM = 100;
// scripts/try-package.mjs installs 0.4.0 and 1.0.0 in every run, so older counts are mostly tests.
const FIRST = '1.1.0';

const systems = [
  ['Windows', /windows.*\.exe$/],
  ['Mac', /macos.*\.dmg$/],
  ['Linux', /linux.*(\.deb|\.AppImage|-setup\.tar\.gz)$/],
];

/**
 * Release checks fetch every file, so each file starts with the same automatic downloads.
 * People do not fetch signatures. The least fetched signature shows how many to leave out.
 */
export function countInstallers(releases) {
  const by = { Windows: 0, Mac: 0, Linux: 0 };
  for (const { assets, draft, tag_name } of releases) {
    if (draft || tag_name.replace(/^v/, '').localeCompare(FIRST, 'en', { numeric: true }) < 0) continue;
    const signatures = assets.filter((a) => a.name.endsWith('.sig'));
    const automatic = Math.min(...(signatures.length ? signatures : assets).map((a) => a.download_count));
    for (const asset of assets) {
      const system = systems.find(([, pattern]) => pattern.test(asset.name))?.[0];
      if (system) by[system] += Math.max(0, asset.download_count - automatic);
    }
  }
  return { total: by.Windows + by.Mac + by.Linux, ...by };
}

const escape = (text) => String(text).replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
const number = (n) => n.toLocaleString('en-IE');

export function drawCard({ version, date, count }) {
  const day = new Date(date).toLocaleDateString('en-IE', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
  const shown = count.total >= SHOW_FROM;
  let right = `<text x="580" y="112" class="b">Free and open source</text>
    <text x="580" y="166" class="s">Every installer has a published checksum</text>`;
  if (shown) {
    const left = [580, 812, 988];
    let x = 580;
    const colours = { Windows: '#4ED98A', Mac: '#FFFFFF', Linux: '#F09A00' };
    const parts = systems.map(([name], i) => {
      const width = (560 * count[name]) / count.total;
      const part = `<rect x="${x.toFixed(1)}" y="140" width="${Math.max(0, width - 4).toFixed(1)}" height="16" rx="8" fill="${colours[name]}"/>
    <circle cx="${left[i] + 8}" cy="188" r="7" fill="${colours[name]}"/><text x="${left[i] + 24}" y="198" class="k">${name} ${number(count[name])}</text>`;
      x += width;
      return part;
    });
    right = `<text x="580" y="112" class="b">${number(count.total)} installer downloads</text>
    ${parts.join('\n    ')}`;
  }
  const title = `Version ${version}, ${day}${shown ? `, ${number(count.total)} installer downloads` : ''}`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 240" role="img" aria-labelledby="t">
  <title id="t">${escape(title)}</title>
  <style>
    text { font-family: Inter, -apple-system, BlinkMacSystemFont, 'Segoe UI', Arial, sans-serif; fill: #fff }
    .v { font-size: 84px; font-weight: 800; letter-spacing: -3px }
    .b { font-size: 42px; font-weight: 700; letter-spacing: -1px }
    .s { font-size: 28px; fill: #BAF4D6 }
    .k { font-size: 23px; fill: #DFF5E8 }
  </style>
  <defs>
    <linearGradient id="bg" x2="1" y2="1"><stop stop-color="#0B2A36"/><stop offset="1" stop-color="#0C4A3A"/></linearGradient>
    <clipPath id="r"><rect width="1200" height="240" rx="28"/></clipPath>
  </defs>
  <g clip-path="url(#r)">
    <rect width="1200" height="240" fill="url(#bg)"/>
    <path d="M400 240 620 0h580v240z" fill="#fff" opacity=".045"/>
    <circle cx="74" cy="64" r="8" fill="#4ED98A"><animate attributeName="opacity" values="1;.25;1" dur="2.4s" repeatCount="indefinite"/></circle>
    <text x="96" y="74" class="s">Latest version</text>
    <text x="60" y="158" class="v">${escape(version)}</text>
    <text x="64" y="204" class="s">${escape(day)}</text>
    ${right}
  </g>
</svg>
`;
}

async function api(path) {
  const headers = { accept: 'application/vnd.github+json' };
  if (process.env.GH_TOKEN) headers.authorization = 'Bearer ' + process.env.GH_TOKEN;
  const answer = await fetch(`https://api.github.com/repos/${REPO}/${path}`, { headers, signal: AbortSignal.timeout(30_000) });
  if (!answer.ok) throw new Error(`GitHub answered ${answer.status} for ${path}`);
  return answer.json();
}

async function main(folder) {
  const releases = [];
  for (let page = 1; ; page++) {
    const some = await api(`releases?per_page=100&page=${page}`);
    releases.push(...some);
    if (some.length < 100) break;
  }
  const latest = await api('releases/latest');
  const count = countInstallers(releases);
  mkdirSync(folder, { recursive: true });
  const history = join(folder, 'history.json');
  const days = existsSync(history) ? JSON.parse(readFileSync(history, 'utf8')) : {};
  days[new Date().toISOString().slice(0, 10)] = count;
  writeFileSync(history, JSON.stringify(days, null, 1) + '\n');
  writeFileSync(
    join(folder, 'card.svg'),
    drawCard({ version: latest.tag_name.replace(/^v/, ''), date: latest.published_at, count }),
  );
  const badge = { schemaVersion: 1, label: 'installer downloads', message: number(count.total), color: '0D5C36' };
  writeFileSync(join(folder, 'downloads.json'), JSON.stringify(badge) + '\n');
  console.log(count);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) await main(process.argv[2] ?? 'readme-card');
