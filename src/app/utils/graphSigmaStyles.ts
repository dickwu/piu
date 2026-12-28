import type { SigmaOptions } from 'sigma/types'
import {
  layerFill, sdfCircle, sdfDiamond, sdfSquare,
  pathLine, pathCurved, pathCurvedS, pathStep, pathStepCurved, pathLoop,
} from 'sigma/rendering'
import { getGraphTheme } from './graphThemeConfig'

export function graphPrimitives(): SigmaOptions['primitives'] {
  return {
    depthLayers: ['mutedEdges', 'mutedNodes', 'edges', 'nodes', 'topEdges', 'topNodes', 'selected'],
    nodes: {
      shapes: [sdfCircle(), sdfSquare({ cornerRadius: 0.18 }), sdfDiamond()],
      layers: [
        layerFill(),
        {
          name: 'rim', attributes: [], uniforms: [],
          // A one-pixel inner highlight follows the SDF of every shape.
          glsl: `vec4 layer_rim() {
            float rim = smoothstep(-1.45, -0.35, context.sdf / context.pixelToUV);
            return vec4(1.0, 1.0, 1.0, rim * 0.58);
          }`,
        },
      ],
      label: { font: { family: 'system-ui', weight: '600', size: 13 }, margin: 5 },
      backdrop: {},
    },
    edges: { paths: [pathLine(), pathCurved(), pathCurvedS(), pathStep(), pathStepCurved(), pathLoop()] },
  }
}

export function graphStyles(mode: 'dark' | 'light'): NonNullable<SigmaOptions['styles']> {
  const theme = getGraphTheme(mode)
  return {
    nodes: {
      shape: { attribute: 'entity_type', dict: { collection: 'square', request: 'circle', model: 'diamond' } },
      label: { attribute: 'label' },
      labelColor: theme.labelColor,
      labelSize: 12,
      labelFont: 'system-ui',
      labelBackgroundColor: theme.labelBackground,
      labelBackgroundPadding: 3,
      backdropArea: 'node',
      backdropColor: theme.background,
      backdropBorderWidth: 2,
      backdropBorderColor: theme.labelColor,
      backdropPadding: 3,
      backdropShadowColor: theme.accent,
      backdropShadowBlur: 8,
      cursor: 'pointer',
    },
    edges: {
      path: { attribute: 'edge_type', defaultValue: 'straight', dict: {
        'col-subcol': 'stepCurved', 'col-request': 'straight',
        'req-reqModel': 'curved', 'req-resModel': 'curvedS',
        'model-inherits': 'step', 'model-mixin': 'stepCurved', 'model-fieldRef': 'curved',
      } },
      // The path primitive registers this variable at runtime. Sigma applies
      // parallel spread after evaluating these defaults.
      ...{ curvature: 0.19 },
      selfLoopPath: 'loop', parallelPath: 'curved', parallelSpread: 0.32,
    },
  }
}
