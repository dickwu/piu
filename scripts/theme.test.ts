import { expect, test } from 'bun:test';
import { parseTheme, resolveTheme, useThemeStore, watchTheme } from '../src/app/stores/themeStore';

test('missing and unknown preferences follow the OS', () => {
  for (const value of [null, '', 'auto', 'system']) {
    expect(parseTheme(value)).toBe('system');
    expect(resolveTheme(parseTheme(value), true)).toBe('dark');
    expect(resolveTheme(parseTheme(value), false)).toBe('light');
  }
});

test('explicit theme overrides the OS', () => {
  for (const mode of ['dark', 'light'] as const) {
    expect(resolveTheme(parseTheme(mode), true)).toBe(mode);
    expect(resolveTheme(parseTheme(mode), false)).toBe(mode);
  }
});

test('theme changes persist and OS events only affect system mode', () => {
  const media = Object.assign(new EventTarget(), { matches: true });
  const dataset: Record<string, string> = {};
  const values = new Map<string, string>();
  const mocks = {
    window: { matchMedia: () => media },
    document: { documentElement: { dataset } },
    localStorage: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
    },
  };
  const previous = Object.getOwnPropertyDescriptors(globalThis);
  for (const [key, value] of Object.entries(mocks)) {
    Object.defineProperty(globalThis, key, { configurable: true, value });
  }
  let stop = watchTheme();
  try {
    expect(dataset.theme).toBe('dark');
    media.matches = false;
    media.dispatchEvent(new Event('change'));
    expect(dataset.theme).toBe('light');
    useThemeStore.getState().setMode('dark');
    expect(values.get('piu-theme')).toBe('dark');
    stop();
    useThemeStore.setState(useThemeStore.getInitialState());
    stop = watchTheme();
    expect(dataset.theme).toBe('dark');
    media.dispatchEvent(new Event('change'));
    expect(dataset.theme).toBe('dark');
    useThemeStore.getState().setMode('system');
    expect(dataset.theme).toBe('light');
    expect(values.get('piu-theme')).toBe('system');
  } finally {
    stop();
    useThemeStore.setState(useThemeStore.getInitialState());
    for (const key of Object.keys(mocks)) {
      if (previous[key]) Object.defineProperty(globalThis, key, previous[key]);
      else Reflect.deleteProperty(globalThis, key);
    }
  }
});
