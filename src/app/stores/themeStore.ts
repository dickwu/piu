import { create } from 'zustand';

export type ThemeMode = 'light' | 'dark' | 'system';
export type ResolvedTheme = Exclude<ThemeMode, 'system'>;
export const themeKey = 'piu-theme';
export const darkQuery = '(prefers-color-scheme: dark)';

export function parseTheme(value: string | null): ThemeMode {
  return value === 'light' || value === 'dark' ? value : 'system';
}

export function resolveTheme(mode: ThemeMode, dark: boolean): ResolvedTheme {
  return mode === 'system' ? (dark ? 'dark' : 'light') : mode;
}

interface ThemeState {
  mode: ThemeMode;
  resolved: ResolvedTheme;
  setMode: (mode: ThemeMode) => void;
}

function applyTheme(mode: ThemeMode) {
  const resolved = resolveTheme(mode, window.matchMedia(darkQuery).matches);
  document.documentElement.dataset.theme = resolved;
  useThemeStore.setState({ mode, resolved });
}

export const useThemeStore = create<ThemeState>(() => ({
  mode: 'system',
  resolved: 'light',
  setMode(mode) {
    try {
      localStorage.setItem(themeKey, mode);
    } catch {
      // The webview can still switch themes when storage is unavailable.
    }
    applyTheme(mode);
  },
}));

export function watchTheme() {
  const media = window.matchMedia(darkQuery);
  let mode: ThemeMode = 'system';
  try {
    mode = parseTheme(localStorage.getItem(themeKey));
  } catch {
    // Follow the system if preferences cannot be read.
  }
  applyTheme(mode);
  const onChange = () => {
    if (useThemeStore.getState().mode === 'system') applyTheme('system');
  };
  media.addEventListener('change', onChange);
  return () => media.removeEventListener('change', onChange);
}
