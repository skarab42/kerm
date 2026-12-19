export type ModuleId =
  | 'kerm'
  | 'chat'
  | 'meet'
  | 'mail'
  | 'drive'
  | 'cal'
  | 'contacts'
  | 'paste'
  | 'transfer'
  | 'euria';

export interface ModuleSpec {
  id: ModuleId;
  code: string;
  label: string;
  tagline: string;
  accent: string;
  matrix: number[][];
}

export const MODULES: Record<ModuleId, ModuleSpec> = {
  kerm: {
    id: 'kerm',
    code: 'KRM-00',
    label: 'kerm',
    tagline: 'kSuite. In your terminal.',
    accent: '#C084FC',
    matrix: [
      [0, 1, 0, 0, 0, 2, 0],
      [0, 1, 0, 0, 2, 0, 0],
      [0, 1, 0, 2, 0, 0, 0],
      [0, 1, 1, 0, 0, 0, 0],
      [0, 1, 0, 1, 0, 0, 0],
      [0, 1, 0, 0, 1, 0, 0],
      [0, 1, 0, 0, 0, 1, 0],
    ],
  },
  chat: {
    id: 'chat',
    code: 'KRM-01',
    label: 'kerm-chat',
    tagline: 'Real-time team chat & threads',
    accent: '#38BDF8',
    matrix: [
      [0, 1, 1, 1, 1, 1, 0],
      [1, 0, 0, 0, 0, 0, 1],
      [1, 2, 0, 2, 0, 2, 1],
      [1, 0, 0, 0, 0, 0, 1],
      [0, 1, 1, 1, 1, 1, 0],
      [0, 0, 1, 0, 0, 0, 0],
      [0, 1, 0, 0, 0, 0, 0],
    ],
  },
  meet: {
    id: 'meet',
    code: 'KRM-02',
    label: 'kerm-meet',
    tagline: 'Pure-Rust live voice & video',
    accent: '#34D399',
    matrix: [
      [0, 0, 0, 2, 0, 0, 0],
      [0, 0, 0, 2, 0, 0, 0],
      [0, 1, 0, 2, 0, 1, 0],
      [0, 1, 0, 2, 0, 1, 0],
      [0, 1, 0, 2, 0, 1, 0],
      [0, 0, 0, 2, 0, 0, 0],
      [0, 0, 0, 2, 0, 0, 0],
    ],
  },
  mail: {
    id: 'mail',
    code: 'KRM-03',
    label: 'kerm-mail',
    tagline: 'Inbox & messages',
    accent: '#FB7185',
    matrix: [
      [0, 0, 0, 0, 0, 0, 0],
      [1, 1, 1, 1, 1, 1, 1],
      [1, 2, 0, 0, 0, 2, 1],
      [1, 0, 2, 0, 2, 0, 1],
      [1, 0, 0, 2, 0, 0, 1],
      [1, 0, 0, 0, 0, 0, 1],
      [1, 1, 1, 1, 1, 1, 1],
    ],
  },
  drive: {
    id: 'drive',
    code: 'KRM-04',
    label: 'kerm-drive',
    tagline: 'Cloud files & sync',
    accent: '#818CF8',
    matrix: [
      [0, 0, 0, 0, 0, 0, 0],
      [0, 2, 2, 0, 0, 0, 0],
      [1, 1, 1, 1, 1, 1, 0],
      [1, 0, 0, 0, 0, 0, 1],
      [1, 0, 2, 2, 2, 0, 1],
      [1, 0, 0, 0, 0, 0, 1],
      [1, 1, 1, 1, 1, 1, 1],
    ],
  },
  cal: {
    id: 'cal',
    code: 'KRM-05',
    label: 'kerm-cal',
    tagline: 'Calendar & schedule',
    accent: '#FBBF24',
    matrix: [
      [0, 2, 0, 0, 0, 2, 0],
      [1, 1, 1, 1, 1, 1, 1],
      [1, 0, 0, 0, 0, 0, 1],
      [1, 0, 1, 0, 1, 0, 1],
      [1, 0, 0, 0, 0, 0, 1],
      [1, 0, 1, 0, 2, 0, 1],
      [1, 1, 1, 1, 1, 1, 1],
    ],
  },
  contacts: {
    id: 'contacts',
    code: 'KRM-06',
    label: 'kerm-contacts',
    tagline: 'Directory & people',
    accent: '#FB923C',
    matrix: [
      [0, 0, 2, 2, 2, 0, 0],
      [0, 0, 2, 0, 2, 0, 0],
      [0, 0, 2, 2, 2, 0, 0],
      [0, 0, 0, 0, 0, 0, 0],
      [0, 1, 1, 1, 1, 1, 0],
      [1, 0, 0, 0, 0, 0, 1],
      [1, 1, 1, 1, 1, 1, 1],
    ],
  },
  paste: {
    id: 'paste',
    code: 'KRM-07',
    label: 'kerm-paste',
    tagline: 'Encrypted snippets',
    accent: '#F472B6',
    matrix: [
      [0, 0, 2, 2, 2, 0, 0],
      [0, 1, 0, 0, 0, 1, 0],
      [0, 1, 0, 0, 0, 1, 0],
      [0, 1, 0, 2, 2, 1, 0],
      [0, 1, 0, 2, 0, 1, 0],
      [0, 1, 0, 0, 0, 1, 0],
      [0, 1, 1, 1, 1, 1, 0],
    ],
  },
  transfer: {
    id: 'transfer',
    code: 'KRM-08',
    label: 'kerm-transfer',
    tagline: 'SwissTransfer files',
    accent: '#2DD4BF',
    matrix: [
      [0, 0, 2, 2, 2, 2, 0],
      [0, 0, 0, 0, 2, 2, 0],
      [0, 0, 0, 2, 0, 2, 0],
      [0, 0, 2, 0, 0, 2, 0],
      [1, 0, 0, 0, 0, 0, 1],
      [1, 0, 0, 0, 0, 0, 1],
      [1, 1, 1, 1, 1, 1, 1],
    ],
  },
  euria: {
    id: 'euria',
    code: 'KRM-09',
    label: 'kerm-euria',
    tagline: 'Sovereign AI assistant',
    accent: '#A78BFA',
    matrix: [
      [0, 0, 0, 2, 0, 0, 0],
      [0, 1, 0, 2, 0, 0, 0],
      [0, 0, 2, 2, 2, 0, 0],
      [2, 2, 2, 1, 2, 2, 2],
      [0, 0, 2, 2, 2, 0, 0],
      [0, 0, 0, 2, 0, 1, 0],
      [0, 0, 0, 2, 0, 0, 0],
    ],
  },
};

export const FUTURE_MODULES: ModuleId[] = [
  'mail',
  'drive',
  'cal',
  'contacts',
  'paste',
  'transfer',
  'euria',
];

export const ALL_LED_ACCENTS = [
  MODULES.chat.accent,
  MODULES.meet.accent,
  MODULES.mail.accent,
  MODULES.drive.accent,
  MODULES.cal.accent,
  MODULES.contacts.accent,
  MODULES.paste.accent,
  MODULES.transfer.accent,
  MODULES.euria.accent,
];

export type TuiThemeName = 'charm' | 'tokyo' | 'laurent';

export interface TuiTheme {
  name: TuiThemeName;
  bg: string;
  text: string;
  textMuted: string;
  accent: string;
  accentSecondary: string;
  badgeFg: string;
  divider: string;
  selectionBg: string;
  selectionFg: string;
  badgeUnread: string;
  badgeMention: string;
  statusOnline: string;
  statusAway: string;
  statusOffline: string;
  nicks: [string, string, string, string];
}

// Exact RGB values from crates/core/kerm-tui/src/theme.rs
export const TUI_THEMES: Record<TuiThemeName, TuiTheme> = {
  charm: {
    name: 'charm',
    bg: '#16161F',
    text: '#E8E8F4',
    textMuted: 'rgb(138, 143, 168)',
    accent: 'rgb(177, 156, 255)',
    accentSecondary: 'rgb(102, 217, 239)',
    badgeFg: 'rgb(24, 24, 37)',
    divider: 'rgb(62, 65, 84)',
    selectionBg: 'rgb(49, 47, 68)',
    selectionFg: 'rgb(245, 245, 255)',
    badgeUnread: 'rgb(116, 224, 179)',
    badgeMention: 'rgb(255, 121, 168)',
    statusOnline: 'rgb(116, 224, 179)',
    statusAway: 'rgb(249, 214, 122)',
    statusOffline: 'rgb(108, 112, 134)',
    nicks: [
      'rgb(255, 178, 122)',
      'rgb(102, 217, 239)',
      'rgb(116, 224, 179)',
      'rgb(249, 214, 122)',
    ],
  },
  tokyo: {
    name: 'tokyo',
    bg: '#1A1B26',
    text: '#C0CAF5',
    textMuted: 'rgb(130, 140, 176)',
    accent: 'rgb(122, 162, 247)',
    accentSecondary: 'rgb(125, 207, 255)',
    badgeFg: 'rgb(26, 27, 38)',
    divider: 'rgb(52, 59, 88)',
    selectionBg: 'rgb(40, 52, 87)',
    selectionFg: 'rgb(192, 202, 245)',
    badgeUnread: 'rgb(158, 206, 106)',
    badgeMention: 'rgb(247, 118, 142)',
    statusOnline: 'rgb(158, 206, 106)',
    statusAway: 'rgb(224, 175, 104)',
    statusOffline: 'rgb(86, 95, 137)',
    nicks: [
      'rgb(115, 218, 202)',
      'rgb(187, 154, 247)',
      'rgb(125, 207, 255)',
      'rgb(158, 206, 106)',
    ],
  },
  laurent: {
    name: 'laurent',
    bg: '#231F1C',
    text: '#EBE0C6',
    textMuted: 'rgb(154, 143, 126)',
    accent: 'rgb(235, 224, 198)',
    accentSecondary: 'rgb(204, 186, 152)',
    badgeFg: 'rgb(42, 37, 33)',
    divider: 'rgb(96, 89, 79)',
    selectionBg: 'rgb(74, 67, 58)',
    selectionFg: 'rgb(248, 242, 226)',
    badgeUnread: 'rgb(186, 198, 134)',
    badgeMention: 'rgb(196, 72, 82)',
    statusOnline: 'rgb(164, 184, 112)',
    statusAway: 'rgb(218, 186, 116)',
    statusOffline: 'rgb(124, 115, 102)',
    nicks: [
      'rgb(142, 174, 166)',
      'rgb(204, 186, 152)',
      'rgb(196, 72, 82)',
      'rgb(164, 184, 112)',
    ],
  },
};

export const UI_COLORS = {
  primary: '#F4F4F7',
  secondary: '#C2C2D6',
  muted: '#9A9AB6',
  borderSubtle: 'rgba(255,255,255,0.12)',
} as const;

export const RADIUS = {
  badge: 6,
  card: 10,
  window: 14,
} as const;

export const FONT_SANS =
  "-apple-system, BlinkMacSystemFont, 'Segoe UI', Inter, Helvetica, Arial, sans-serif";
export const FONT_MONO =
  "'Cascadia Code', 'JetBrains Mono', 'Fira Code', ui-monospace, SFMono-Regular, Menlo, Consolas, monospace";
