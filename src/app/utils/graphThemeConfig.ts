import type { EdgeStyleKey } from './apiModelMapLayout';

// Sigma requires concrete colors. Use the same palette for its WebGL reducers
// and the corresponding HTML swatches, even when the graph overrides the app.
export interface GraphThemeConfig {
  background: string;
  labelColor: string;
  labelBackground: string;
  accent: string;
  blast: string;
  found: string;
  entities: Record<string, string>;
  methods: Record<string, string>;
  edges: Record<EdgeStyleKey, string>;
  clusterPalette: string[];
}

export const DARK_THEME: GraphThemeConfig = {
  background: '#141210',
  labelColor: '#f5efe8',
  labelBackground: 'rgba(35,31,28,0.96)',
  accent: '#ff8259',
  blast: '#ff6393',
  found: '#ffe391',
  entities: { collection: '#ffb984', request: '#64d6a0', model: '#a5afff' },
  methods: {
    GET: '#64d6a0', POST: '#ffbd62', PUT: '#86baff', DELETE: '#ff8181',
    PATCH: '#d2a0f9', HEAD: '#6ad5df', OPTIONS: '#ffa0cd',
  },
  edges: {
    'col-subcol': '#d6bca2', 'col-request': '#ad9b89',
    'req-reqModel': '#ffbd62', 'req-resModel': '#64d6a0',
    'model-inherits': '#a5afff', 'model-mixin': '#d2a0f9', 'model-fieldRef': '#6ad5df',
  },
  clusterPalette: [
    '#ff916b', '#64d6a0', '#c4a3ff', '#ff858c', '#efc766', '#f58ec6',
    '#85b9ee', '#72cfc6', '#abc974', '#aaa8f3', '#df92ed', '#ecae75',
  ],
};

export const LIGHT_THEME: GraphThemeConfig = {
  background: '#faf8f5',
  labelColor: '#1f1a17',
  labelBackground: 'rgba(255,253,249,0.97)',
  accent: '#c73f1e',
  blast: '#b3134b',
  found: '#996400',
  entities: { collection: '#aa4814', request: '#146b47', model: '#4f55b4' },
  methods: {
    GET: '#146b47', POST: '#905400', PUT: '#215e9d', DELETE: '#b52735',
    PATCH: '#783895', HEAD: '#046573', OPTIONS: '#9b3565',
  },
  edges: {
    'col-subcol': '#705945', 'col-request': '#786958',
    'req-reqModel': '#905400', 'req-resModel': '#146b47',
    'model-inherits': '#4f55b4', 'model-mixin': '#783895', 'model-fieldRef': '#046573',
  },
  clusterPalette: [
    '#b84620', '#146b47', '#7749ad', '#b43b50', '#915d07', '#9b3565',
    '#3565a3', '#15736f', '#4e762a', '#5257b1', '#9039ad', '#a15217',
  ],
};

// Cluster metadata survives theme changes. Resolve its swatches against the
// graph's local color-scheme without rebuilding communities or moving nodes.
export const clusterColors = LIGHT_THEME.clusterPalette.map(
  (color, index) => `light-dark(${color}, ${DARK_THEME.clusterPalette[index]})`,
);

export function getGraphTheme(mode: 'dark' | 'light'): GraphThemeConfig {
  return mode === 'dark' ? DARK_THEME : LIGHT_THEME;
}
