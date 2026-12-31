/** The list of developer tools. The picker needs only this; what a tool does is loaded when it is opened. */

export type DevToolId =
  'structured' | 'codegen' | 'text' | 'utilities' | 'logs-env' | 'http-jwt' | 'design' | 'codes' | 'email' | 'api';

export type DevToolCode = 'U01' | 'U02' | 'U03' | 'U04' | 'U05' | 'U06' | 'U07' | 'U08' | 'U09' | 'U10';

export interface DevToolExample {
  label: string;
  input: string;
  secondaryInput?: string;
  mode?: string;
}

export interface DevToolSpec {
  id: DevToolId;
  code: DevToolCode;
  title: string;
  category: string;
  summary: string;
  keywords: readonly string[];
  privacyBadge?: string;
  example: DevToolExample;
}

export const UNVERIFIED_JWT_BADGE = 'Unverified — signature not checked';

/** Sample unsigned demo token (alg: none) used only as a synthetic example payload. */
const EXAMPLE_JWT =
  'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.' +
  'eyJzdWIiOiJ1c2VyXzQyIiwibmFtZSI6IkFkYSBMb3ZlbGFjZSIsInJvbGUiOiJyZXZpZXdlciIsImlhdCI6MTczNTY4OTYwMCwiZXhwIjoxNzk4NzYxNjAwfQ.' +
  'synthetic_signature_not_checked';

const EXAMPLE_HAR = JSON.stringify(
  {
    log: {
      version: '1.2',
      entries: [
        {
          startedDateTime: '2026-01-15T10:20:30.000Z',
          time: 142,
          request: {
            method: 'POST',
            url: 'https://api.example.test/v1/orders?page=2&api_key=sk_live_example_998877',
            headers: [
              { name: 'Accept', value: 'application/json' },
              { name: 'Authorization', value: 'Bearer eyJhbGciOiJIUzI1NiJ9.example.sig' },
              { name: 'Cookie', value: 'session_id=sess_example_secret_123' },
            ],
            postData: {
              mimeType: 'application/json',
              text: '{"orderId":1042,"secretNote":"private"}',
            },
          },
          response: {
            status: 200,
            statusText: 'OK',
            headers: [
              { name: 'Content-Type', value: 'application/json' },
              { name: 'Set-Cookie', value: 'refresh_token=ref_example_secret_456; HttpOnly' },
            ],
            content: {
              size: 48,
              mimeType: 'application/json',
              text: '{"status":"accepted","token":"tok_hidden_body"}',
            },
          },
        },
      ],
    },
  },
  null,
  2,
);

export const DEV_TOOLS: readonly DevToolSpec[] = [
  {
    id: 'structured',
    code: 'U01',
    title: 'JSON Studio',
    category: 'Data',
    summary: 'Inspect, format, compare and convert structured data or generate code from JSON.',
    keywords: [
      'json',
      'format',
      'minify',
      'validate',
      'compare',
      'diff',
      'u01',
      'u02',
      'tree',
      'graph',
      'table',
      'yaml',
      'xml',
      'csv',
      'toml',
      'typescript',
      'dart',
      'php',
      'sql',
      'insert',
      'model',
      'codegen',
      'formatter',
      'validator',
      'schema',
      'repair',
      'to',
    ],
    example: {
      label: 'Sample JSON record',
      mode: 'format',
      input: '{"service":"quirehut","version":2,"offline":true,"actions":["format","minify","compare"]}',
      secondaryInput: '{"service":"quirehut","version":3,"offline":true,"actions":["format","compare"]}',
    },
  },
  {
    id: 'text',
    code: 'U03',
    title: 'Text & Encoding',
    category: 'Text',
    summary: 'Transform Base64, URLs, HTML entities and Unicode, sort lines or build a pipeline.',
    keywords: [
      'base64',
      'url',
      'html',
      'entities',
      'unicode',
      'utf8',
      'utf-16',
      'windows-1252',
      'iso-8859-1',
      'sort',
      'dedup',
      'escape',
      'case',
      'statistics',
      'query',
      'u03',
    ],
    example: {
      label: 'Sample multilingual text',
      mode: 'base64-encode',
      input: 'QuireHut — offline tools & café 100% local',
    },
  },
  {
    id: 'logs-env',
    code: 'U05',
    title: 'Logs & .env Compare',
    category: 'Diagnostics',
    summary: 'Filter large logs by level or time and compare two .env files with likely secrets masked.',
    keywords: ['log', 'logs', 'env', 'dotenv', 'compare', 'secrets', 'mask', 'u05'],
    privacyBadge: 'Likely secrets masked by default',
    example: {
      label: 'Sample .env files',
      mode: 'env-compare',
      input: 'APP_ENV=staging\nPORT=8080\nAPI_SECRET=staging_secret_value_111\nDATABASE_URL=postgres://user:pass@localhost/app',
      secondaryInput:
        'APP_ENV=production\nPORT=8080\nAPI_SECRET=prod_secret_value_999\nDATABASE_URL=postgres://user:pass@localhost/app\nFEATURE_OFFLINE=true',
    },
  },
  {
    id: 'http-jwt',
    code: 'U06',
    title: 'HAR & JWT Inspector',
    category: 'Network',
    summary:
      'Inspect local HAR captures with sensitive fields masked by default and decode JWT claims locally without signature verification. Check paths and custom fields before sharing.',
    keywords: [
      'har',
      'http',
      'jwt',
      'decoder',
      'compare',
      'timing',
      'token',
      'claims',
      'headers',
      'cookies',
      'bearer',
      'unverified',
      'u06',
    ],
    privacyBadge: UNVERIFIED_JWT_BADGE,
    example: {
      label: 'Sample JWT & HAR',
      mode: 'jwt',
      input: EXAMPLE_JWT,
      secondaryInput: EXAMPLE_HAR,
    },
  },
  {
    id: 'email',
    code: 'U09',
    title: 'Email Sandbox',
    category: 'Email',
    summary:
      'Capture, inspect and test local email over SMTP without delivering anything to real recipients. Multiple projects, failure simulations, REST API and CLI.',
    keywords: [
      'email',
      'sandbox',
      'smtp',
      'mail',
      'testing',
      'mail testing',
      'email testing',
      'local mail',
      'mail catcher',
      'mailpit',
      'mailhog',
      'mailtrap',
      'email preview',
      'inbox',
      'otp',
      'verification code',
      'eml',
      'u09',
    ],
    privacyBadge: 'On this computer — never delivers',
    example: {
      label: 'Local Email Sandbox',
      mode: 'inbox',
      input: '',
    },
  },
  {
    id: 'codes',
    code: 'U08',
    title: 'QR & Barcodes',
    category: 'Codes',
    summary: 'Create QR codes, EAN-13 or Code 128 barcodes. Check an image or export a batch of printable PDF labels.',
    keywords: [
      'qr',
      'barcode',
      'ean',
      'ean-13',
      'code128',
      'code 128',
      'wifi',
      'vcard',
      'url',
      'check digit',
      'contacts',
      'links',
      'wi-fi',
      'calendar',
      'sms',
      'svg',
      'png',
      'jpeg',
      'u08',
    ],
    privacyBadge: 'On this computer — links and Wi-Fi codes stay inactive',
    example: {
      label: 'Sample EAN-13',
      mode: 'ean13',
      input: '4006381333931',
    },
  },
  {
    id: 'design',
    code: 'U07',
    title: 'Design & Web Helpers',
    category: 'Design',
    summary:
      'WCAG colour contrast, CSS gradients and units, a sandboxed HTML preview, and removing scripts and remote links from HTML or SVG.',
    keywords: [
      'svg',
      'wcag',
      'contrast',
      'color',
      'colour',
      'gradient',
      'css',
      'units',
      'rem',
      'px',
      'html',
      'render',
      'preview',
      'u07',
    ],
    privacyBadge: 'Inert preview — scripts & remote resources blocked',
    example: {
      label: 'Sample HTML snippet',
      mode: 'contrast',
      input:
        '<div class="card"><h3>Offline card</h3><p>Safe text only.</p><script>alert("blocked")</script><img src="https://example.test/pixel.png" onerror="alert(1)"></div>',
    },
  },
  {
    id: 'utilities',
    code: 'U04',
    title: 'Dev Utilities',
    category: 'Utilities',
    summary: 'Test regular expressions, generate UUID v4 or v7, convert Unix times and preview cron schedules.',
    keywords: ['regex', 'uuid', 'unix', 'timestamp', 'time zone', 'timezone', 'cron', 'u04'],
    example: {
      label: 'Sample regex & text',
      mode: 'regex',
      input: 'INV-2026-0042 paid\nINV-2026-0043 pending\nINV-2026-0044 paid',
      secondaryInput: 'INV-(\\d{4})-(\\d{4})',
    },
  },
  {
    id: 'api',
    code: 'U10',
    title: 'API Studio',
    category: 'API',
    summary: 'Test requests locally or allow connections to other servers.',
    keywords: ['mock server', 'sample data', 'local requests'],
    example: { label: 'Orders', input: '' },
  },
];

export function devToolById(id: DevToolId): DevToolSpec {
  return DEV_TOOLS.find((t) => t.id === id) ?? DEV_TOOLS[0]!;
}

/** Filters the developer tool catalogue by query tokens across id, code, title, category, summary, and keywords. */
export function searchDevTools(query: string): DevToolSpec[] {
  const normalized = query.trim().toLowerCase();
  if (!normalized) return [...DEV_TOOLS];
  const tokens = normalized.split(/\s+/).filter(Boolean);
  return DEV_TOOLS.filter((tool) => {
    const haystack = [tool.id, tool.code, tool.title, tool.category, tool.summary, ...tool.keywords].join(' ').toLowerCase();
    return tokens.every((tok) => haystack.includes(tok));
  });
}
