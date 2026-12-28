'use client';

import { ConfigProvider, App } from 'antd';
import { useLayoutEffect, type ReactNode } from 'react';
import { useGraphStore } from './stores/graphStore';
import { useThemeStore, watchTheme } from './stores/themeStore';
import { getAppTheme } from './utils/appTheme';

export function Providers({ children }: { children: ReactNode }) {
  const resolved = useThemeStore((s) => s.resolved);
  useLayoutEffect(watchTheme, []);
  // Manual graph overrides last until the app changes appearance.
  useLayoutEffect(() => {
    useGraphStore.setState({ graphTheme: useThemeStore.getState().resolved });
  }, [resolved]);

  return (
    <ConfigProvider theme={getAppTheme(resolved)}>
      <App>{children}</App>
    </ConfigProvider>
  );
}
