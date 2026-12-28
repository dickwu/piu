import { theme, type ThemeConfig } from 'antd';
import type { ResolvedTheme } from '../stores/themeStore';

export function getAppTheme(mode: ResolvedTheme): ThemeConfig {
  const dark = mode === 'dark';
  const primary = dark ? '#f26b42' : '#c73f1e';
  const primaryHover = dark ? '#ff8259' : '#d14622';
  const primaryActive = dark ? '#e65e35' : '#a73519';
  const canvas = dark ? '#141210' : '#faf8f5';
  const panel = dark ? '#1b1815' : '#f4efe8';
  const surface = dark ? '#231f1c' : '#ffffff';
  const elevated = dark ? '#292420' : '#ffffff';
  const border = dark ? '#332c26' : '#e6ddd3';
  const text = dark ? '#f5efe8' : '#1f1a17';
  const secondary = dark ? '#aba095' : '#63584f';
  const tertiary = dark ? '#a5998e' : '#75685e';
  const hover = dark ? '#2c2622' : '#efe9e2';
  const selected = dark ? '#432b22' : '#fbe9e1';
  const activeHover = dark ? '#533329' : '#f9dfd3';
  const input = { activeBorderColor: primary, hoverBorderColor: primaryHover };

  return {
    algorithm: dark ? theme.darkAlgorithm : theme.defaultAlgorithm,
    token: {
      colorPrimary: primary,
      colorPrimaryHover: primaryHover,
      colorPrimaryActive: primaryActive,
      colorPrimaryBg: selected,
      colorPrimaryBgHover: activeHover,
      colorLink: primary,
      colorLinkHover: primaryHover,
      colorLinkActive: primaryActive,
      colorBgBase: dark ? canvas : '#fffdf9',
      colorBgLayout: canvas,
      colorBgContainer: surface,
      colorBgElevated: elevated,
      colorBgMask: dark ? '#0c0806ad' : '#29191055',
      colorBorder: border,
      colorBorderSecondary: dark ? '#302a25' : '#eee7df',
      colorSplit: border,
      colorTextBase: text,
      colorText: text,
      colorTextSecondary: secondary,
      colorTextTertiary: tertiary,
      colorTextQuaternary: dark ? '#91857c' : '#897b70',
      colorTextPlaceholder: tertiary,
      colorFill: dark ? '#fff1db2b' : '#49260026',
      colorFillSecondary: dark ? '#fff1db1c' : '#49260017',
      colorFillTertiary: dark ? '#fff1db12' : '#4926000e',
      colorFillQuaternary: dark ? '#fff1db09' : '#49260008',
      controlItemBgActive: selected,
      controlItemBgActiveHover: activeHover,
      controlItemBgHover: hover,
      colorSuccess: dark ? '#64d6a0' : '#146b47',
      colorWarning: dark ? '#ffbd62' : '#905400',
      colorError: dark ? '#ff8181' : '#b52735',
      colorInfo: dark ? '#86baff' : '#215e9d',
      borderRadius: 6,
      borderRadiusLG: 10,
      borderRadiusSM: 4,
      fontFamily: 'var(--font-ui)',
      fontFamilyCode: 'var(--font-code)',
      fontSize: 13,
      controlHeight: 32,
      controlHeightSM: 26,
    },
    components: {
      Button: {
        primaryColor: dark ? '#24130c' : '#ffffff',
        dangerColor: dark ? '#24130c' : '#ffffff',
        primaryShadow: 'none',
        defaultBg: surface,
        defaultBorderColor: border,
      },
      Input: input,
      InputNumber: input,
      Select: { optionActiveBg: hover, optionSelectedBg: selected },
      Tree: { nodeHoverBg: hover, nodeSelectedBg: selected, nodeSelectedColor: text },
      Tabs: { inkBarColor: primary, itemActiveColor: primary, itemHoverColor: text, itemSelectedColor: primary },
      Modal: { contentBg: surface, headerBg: surface, footerBg: surface },
      Drawer: { colorBgElevated: surface },
      Table: { headerBg: panel, rowHoverBg: hover, rowSelectedBg: selected },
      Layout: {
        headerBg: 'transparent',
        bodyBg: canvas,
        footerBg: 'transparent',
        siderBg: panel,
        headerPadding: '0',
        footerPadding: '0',
      },
      Menu: { itemHoverBg: hover, itemSelectedBg: selected, itemSelectedColor: primary },
      Dropdown: { colorBgElevated: elevated, controlItemBgHover: hover },
      Tooltip: { colorBgSpotlight: '#392f29', colorTextLightSolid: '#fffaf5' },
      Segmented: {
        trackBg: panel,
        itemColor: secondary,
        itemHoverBg: hover,
        itemSelectedBg: elevated,
        itemSelectedColor: primary,
      },
    },
  };
}
