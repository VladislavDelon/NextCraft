/** Interface preferences (theme, colors, background, motion), stored per device. */
export interface UiPrefs {
  motion: 'on' | 'off';
  speed: 'slow' | 'normal' | 'fast';
  stagger: boolean;
  /** Slow background movement; off by default because it repaints constantly. */
  drift: boolean;
  hover: boolean;
  /** Click sound on buttons. */
  sound: boolean;
  /** Animated home backgrounds (twinkling stars, windmill, aurora…). */
  animatedBg: boolean;
  /** Winter decor: snow caps, drifts and lights. */
  winter: boolean;
  /** Falling snow on every page (independent of `winter`). */
  snowfall: boolean;
  /** Snowflake size, 1 (tiny dots) .. 5 (large snowflakes). */
  snowSize: number;
  /** Background music from `data/music`. */
  music: boolean;
  /** Music volume, 0..100. */
  musicVolume: number;
  musicMode: 'sequence' | 'repeat' | 'shuffle';
  /** File name of the selected track (used by `repeat` and as the first track). */
  musicTrack: string;
  theme: 'dark' | 'light' | 'system';
  /** Hex color, `#rrggbb`. */
  accent: string;
  background: 'sunset' | 'mountains' | 'aurora' | 'custom';
  /** Data URL of the user's own home background. */
  customBackground?: string;
}

export const ACCENTS = [
  { color: '#34d399', label: 'Мятный' },
  { color: '#38bdf8', label: 'Голубой' },
  { color: '#a78bfa', label: 'Фиолетовый' },
  { color: '#f472b6', label: 'Розовый' },
  { color: '#fb923c', label: 'Оранжевый' },
];

export const BACKGROUNDS = [
  { id: 'sunset', label: 'Закат' },
  { id: 'mountains', label: 'Горы' },
  { id: 'aurora', label: 'Сияние' },
] as const;

const KEY = 'nextcraft.ui';
export const UI_PREFS_EVENT = 'nextcraft:ui-prefs';

/** Art file for a built-in background; the animated variant when enabled. */
export function backgroundArt(id: string, prefs: Pick<UiPrefs, 'animatedBg' | 'motion'>): string {
  return `/art/bg-${id}${prefs.animatedBg && prefs.motion === 'on' ? '-live' : ''}.svg`;
}
const SPEEDS: Record<UiPrefs['speed'], string> = { slow: '1.8', normal: '1', fast: '0.55' };
const DEFAULTS: UiPrefs = {
  motion: 'on',
  speed: 'normal',
  stagger: true,
  drift: false,
  hover: true,
  sound: true,
  animatedBg: true,
  winter: false,
  snowfall: false,
  snowSize: 2,
  music: true,
  musicVolume: 35,
  musicMode: 'sequence',
  musicTrack: '',
  theme: 'dark',
  accent: ACCENTS[0].color,
  background: 'sunset',
};
const lightQuery = window.matchMedia('(prefers-color-scheme: light)');

export function loadUiPrefs(): UiPrefs {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? '{}') };
  } catch {
    return DEFAULTS;
  }
}

/** Mixes a `#rrggbb` color towards white (amount > 0) or black (amount < 0). */
function mix(hex: string, amount: number): number[] {
  const target = amount > 0 ? 255 : 0;
  return [1, 3, 5].map((i) => {
    const v = parseInt(hex.slice(i, i + 2), 16);
    return Math.round(v + (target - v) * Math.abs(amount));
  });
}

export function applyUiPrefs(prefs: UiPrefs): void {
  const root = document.documentElement;
  const flag = (value: boolean) => (value ? 'on' : 'off');
  root.dataset.motion = prefs.motion;
  root.dataset.stagger = flag(prefs.stagger);
  root.dataset.ambient = flag(prefs.drift);
  root.dataset.hover = flag(prefs.hover);
  root.dataset.sound = flag(prefs.sound);
  root.dataset.winter = flag(prefs.winter);
  const light = prefs.theme === 'light' || (prefs.theme === 'system' && lightQuery.matches);
  root.dataset.theme = light ? 'light' : 'dark';

  const set = (name: string, value: string) => root.style.setProperty(name, value);
  set('--speed', SPEEDS[prefs.speed] ?? '1');
  set('--accent-rgb', mix(prefs.accent, 0).join(' '));
  set('--accent', prefs.accent);
  set('--accent-2', `rgb(${mix(prefs.accent, light ? -0.45 : 0.3).join(' ')})`);
  set('--accent-strong', `rgb(${mix(prefs.accent, -0.2).join(' ')})`);
  const custom = prefs.background === 'custom' && prefs.customBackground;
  set('--home-bg', `url("${custom || backgroundArt(prefs.background === 'custom' ? 'sunset' : prefs.background, prefs)}")`);
}

export function saveUiPrefs(prefs: UiPrefs): void {
  localStorage.setItem(KEY, JSON.stringify(prefs));
  applyUiPrefs(prefs);
  window.dispatchEvent(new Event(UI_PREFS_EVENT));
}

lightQuery.addEventListener('change', () => applyUiPrefs(loadUiPrefs()));
