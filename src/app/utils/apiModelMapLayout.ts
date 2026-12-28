// ---------------------------------------------------------------------------
// Node data shapes (used by MapDetailPanel, graphDataTransform)
// ---------------------------------------------------------------------------

export interface CollectionNodeData extends Record<string, unknown> {
  name: string;
  pathPrefix: string | null;
  requestCount: number;
}

export interface RequestNodeData extends Record<string, unknown> {
  name: string;
  method: string;
  url: string;
}

export interface ModelNodeData extends Record<string, unknown> {
  name: string;
  fieldCount: number;
  fieldPreview: Array<{ name: string; type: string; required: boolean }>;
}

// ---------------------------------------------------------------------------
// Edge style constants
// ---------------------------------------------------------------------------

export const EDGE_STYLES = {
  'col-subcol': { strokeWidth: 1.2 },
  'col-request': { strokeWidth: 0.8, strokeDasharray: '4 3' },
  'req-reqModel': { strokeWidth: 1.5 },
  'req-resModel': { strokeWidth: 1.5 },
  'model-inherits': { strokeWidth: 1.5 },
  'model-mixin': { strokeWidth: 1, strokeDasharray: '6 3' },
  'model-fieldRef': { strokeWidth: 0.8 },
} as const;

export type EdgeStyleKey = keyof typeof EDGE_STYLES;

// ---------------------------------------------------------------------------
// Geometry constants
// ---------------------------------------------------------------------------

/** Node size in Sigma graph units (not pixels). Sigma scales this via camera. */
export const NODE_RADIUS = 12;
export const NODE_DIAMETER = NODE_RADIUS * 2;
