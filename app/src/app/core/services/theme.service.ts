import { computed, effect, Injectable, signal } from '@angular/core';

export type Theme = 'system' | 'nocturne' | 'jour' | 'encre';
export type Look = Exclude<Theme, 'system'>;
export type Accent = 'vert' | 'violet' | 'rose' | 'orange' | 'blanc' | 'custom';
export type TextSize = 'small' | 'normal' | 'large';

/** The tokens one can recolor in Settings › Appearance (without the leading --). */
export const TOKENS = [
  'surface-frame',
  'surface-base',
  'surface-panel',
  'surface-raised',
  'surface-sunken',
  'content-primary',
  'content-secondary',
  'border-subtle',
] as const;
export type Token = (typeof TOKENS)[number];

export interface Appearance {
  theme: Theme;
  accent: Accent;
  /** The accent when `accent` is custom. */
  accentColor: string;
  /** Their own colors, per theme: a dark background makes no sense on Day. */
  colors: Partial<Record<Look, Partial<Record<Token, string>>>>;
  /** With a wallpaper: how opaque the surfaces over it stay (0.3 to 1), its blur in px. */
  veil: number;
  blur: number;
  text: TextSize;
  /** Fewer animations, whatever the system says. */
  reduceMotion: boolean;
}

const KEY = 'chaton.appearance';
/** Apart: a data URL of up to a megabyte or two, not rewritten with every setting. */
const WALLPAPER = 'chaton.wallpaper';
/** The surfaces a wallpaper shows through. */
const SEE_THROUGH = ['surface-frame', 'surface-base', 'surface-panel'] as const;
const DEFAULT: Appearance = {
  theme: 'nocturne',
  accent: 'vert',
  accentColor: '#3ee07f',
  colors: {},
  veil: 0.8,
  blur: 0,
  text: 'normal',
  reduceMotion: false,
};

/**
 * How the app looks on this device (not synced): a built-in theme and preferences as data
 * attributes on <html> (styles/_themes.scss), then their own colors inline, on top.
 */
@Injectable({ providedIn: 'root' })
export class ThemeService {
  public readonly appearance = signal<Appearance>({ ...DEFAULT, ...this.saved() });
  /** Their background image, on this device only (a data URL). */
  public readonly wallpaper = signal(localStorage.getItem(WALLPAPER));
  /** The see-through surfaces' colors before the veil. */
  private solid: Partial<Record<Token, string>> = {};
  private readonly light = matchMedia('(prefers-color-scheme: light)');
  private readonly systemLight = signal(this.light.matches);
  /** The theme shown, System resolved. */
  public readonly look = computed<Look>(() => {
    const theme = this.appearance().theme;
    if (theme !== 'system') return theme;
    return this.systemLight() ? 'jour' : 'nocturne';
  });

  constructor() {
    this.light.addEventListener('change', (e) => this.systemLight.set(e.matches));
    effect(() => {
      const a = this.appearance();
      const root = document.documentElement;
      root.dataset['theme'] = this.look();
      this.toggle('accent', a.accent === 'vert' ? null : a.accent);
      this.toggle('text', a.text === 'normal' ? null : a.text);
      this.toggle('motion', a.reduceMotion ? 'reduce' : null);

      const colors = a.colors[this.look()] ?? {};
      for (const token of TOKENS) this.paint(`--${token}`, colors[token]);
      const custom = a.accent === 'custom' ? a.accentColor : undefined;
      this.paint('--accent', custom);
      this.paint('--accent-rgb', custom && rgb(custom).join(' '));
      this.paint('--accent-ink', custom && ink(custom));

      const wallpaper = this.wallpaper();
      this.toggle('wallpaper', wallpaper ? 'on' : null);
      this.paint('--wallpaper', wallpaper ? `url("${wallpaper}")` : undefined);
      this.paint('--wallpaper-blur', wallpaper ? `${a.blur}px` : undefined);
      // Read after the colors above: their own or the theme's, made see-through.
      this.solid = {};
      if (wallpaper) {
        for (const token of SEE_THROUGH) {
          const color = this.current(token);
          this.solid[token] = color;
          this.paint(`--${token}`, `color-mix(in srgb, ${color} ${a.veil * 100}%, transparent)`);
        }
      }
      localStorage.setItem(KEY, JSON.stringify(a));
    });
  }

  /** Throws when the image doesn't fit in local storage. */
  public setWallpaper(url: string | null): void {
    if (url) localStorage.setItem(WALLPAPER, url);
    else localStorage.removeItem(WALLPAPER);
    this.wallpaper.set(url);
  }

  public set(change: Partial<Appearance>): void {
    this.appearance.update((a) => ({ ...a, ...change }));
  }

  /** One of their colors on the current theme; none puts the theme's back. */
  public setColor(token: Token, color: string | null): void {
    this.appearance.update((a) => {
      const look = { ...a.colors[this.look()] };
      if (color) look[token] = color;
      else delete look[token];
      return { ...a, colors: { ...a.colors, [this.look()]: look } };
    });
  }

  /** What a token is now, as #rrggbb when it is one (to start the picker from). */
  public current(token: Token): string {
    return (
      this.solid[token] ??
      getComputedStyle(document.documentElement).getPropertyValue(`--${token}`).trim()
    );
  }

  private paint(name: string, value: string | undefined): void {
    const style = document.documentElement.style;
    if (value) style.setProperty(name, value);
    else style.removeProperty(name);
  }

  private toggle(name: string, value: string | null): void {
    const root = document.documentElement.dataset;
    if (value) root[name] = value;
    else delete root[name];
  }

  private saved(): Partial<Appearance> {
    try {
      return JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<Appearance>;
    } catch {
      return {};
    }
  }
}

function rgb(hex: string): number[] {
  return [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
}

/** Text on the accent: dark on a light one, white on a dark one (WCAG luminance). */
function ink(hex: string): string {
  const [r, g, b] = rgb(hex).map((c) => {
    const s = c / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.18 ? '#0b0b17' : '#ffffff';
}
