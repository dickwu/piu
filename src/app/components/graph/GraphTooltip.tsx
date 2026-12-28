'use client';

import { useGraphTheme } from '../../hooks/useGraphTheme';
import { getApiIndex } from '../../utils/graphImpact';

import { useEffect, useState, type RefObject } from 'react';
import type { CSSProperties } from 'react';
import type Sigma from 'sigma';
import { useGraphStore } from '../../stores/graphStore';


// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

const HOVER_DELAY_MS = 200;
const TOOLTIP_OFFSET_X = 16;
const TOOLTIP_OFFSET_Y = 12;


const EDGE_TYPE_LABELS: Record<string, string> = {
  'req-reqModel': 'req body',
  'req-resModel': 'res body',
  'model-inherits': 'inherits',
  'model-mixin': 'mixin',
  'model-fieldRef': 'field ref',
  'col-subcol': 'subcollection',
  'col-request': 'owns',
};

// ---------------------------------------------------------------------------
// Style helpers
// ---------------------------------------------------------------------------

const tooltipStyle: CSSProperties = {
  position: 'absolute',
  zIndex: 15,
  background: 'var(--glass-popup)',
  backdropFilter: 'blur(12px)',
  border: '1px solid var(--border)',
  borderRadius: 8,
  padding: '10px 14px',
  width: 'min(270px, calc(100% - 16px))',
  maxHeight: 'calc(100% - 20px)',
  overflow: 'hidden',
  maxWidth: 280,
  boxShadow: '0 4px 20px var(--shadow-popup)',
  fontFamily: 'var(--font-ui)',
  pointerEvents: 'none',
  display: 'flex',
  flexDirection: 'column',
  gap: 6,
};

// ---------------------------------------------------------------------------
// Props
// ---------------------------------------------------------------------------

interface GraphTooltipProps {
  sigmaRef: RefObject<Sigma | null>;
}

// ---------------------------------------------------------------------------
// Mouse position tracker
// ---------------------------------------------------------------------------

interface MousePos {
  width: number;
  height: number;
  clientX: number;
  clientY: number;
}

// ---------------------------------------------------------------------------
// Component
// ---------------------------------------------------------------------------

export default function GraphTooltip({ sigmaRef }: GraphTooltipProps) {
  const { entities } = useGraphTheme();
  const hoveredNodeId = useGraphStore((s) => s.hoveredNodeId);
  const graph = useGraphStore((s) => s.graph);
  const [position, setPosition] = useState<MousePos | null>(null);

  useEffect(() => {
    setPosition(null);
    const sigma = sigmaRef.current;
    if (!sigma || !hoveredNodeId || !graph?.hasNode(hoveredNodeId)) return;
    const update = () => {
      const data = sigma.getNodeDisplayData(hoveredNodeId);
      if (!data || data.visibility === 'hidden') return setPosition(null);
      const point = sigma.framedGraphToViewport(data);
      setPosition({ ...sigma.getDimensions(), clientX: Math.round(point.x), clientY: Math.round(point.y) });
    };
    const timer = setTimeout(() => {
      update();
      sigma.on('afterRender', update);
    }, HOVER_DELAY_MS);
    return () => {
      clearTimeout(timer);
      sigma.off('afterRender', update);
    };
  }, [hoveredNodeId, graph, sigmaRef]);

  if (!position || !hoveredNodeId || !graph?.hasNode(hoveredNodeId)) return null;
  const { width, height } = position;
  const left = Math.max(8, Math.min(width - 278, position.clientX +
    (position.clientX + 298 > width ? -270 - TOOLTIP_OFFSET_X : TOOLTIP_OFFSET_X)));
  const vertical = position.clientY > height / 2
    ? { bottom: Math.max(8, height - position.clientY + TOOLTIP_OFFSET_Y) }
    : { top: Math.max(8, position.clientY + TOOLTIP_OFFSET_Y) };

  // ---------------------------------------------------------------------------
  const attrs = graph.getNodeAttributes(hoveredNodeId);
  const entityType = (attrs.entity_type as string) ?? 'request';
  const props = (attrs.properties ?? {}) as Record<string, unknown>;

  const { parents, owners } = getApiIndex(graph);
  const parent = parents.get(hoveredNodeId);
  const count = owners.get(hoveredNodeId)?.size ?? 0;

  // Collect outgoing edges (max 3)
  const outEdges: Array<{ targetLabel: string; edgeType: string }> = [];
  graph.forEachOutEdge(hoveredNodeId, (_edgeId, edgeAttrs, _src, target) => {
    if (outEdges.length >= 3) return;
    const targetAttrs = graph.getNodeAttributes(target);
    outEdges.push({
      targetLabel: (targetAttrs.label as string) ?? target,
      edgeType: (edgeAttrs.edge_type as string) ?? '',
    });
  });

  const typeColor = entities[entityType] ?? 'var(--text-tertiary)';
  const typeBg = `color-mix(in srgb, ${typeColor} 10%, transparent)`;

  return (
    <div
      style={{
        ...tooltipStyle,
        left,
        ...vertical,
      }}
    >
      {/* Entity type badge + name */}
      <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
        {entityType === 'request' ? (
          <MethodBadge method={(props.method as string) ?? 'GET'} />
        ) : (
          <span
            style={{
              background: typeBg,
              color: typeColor,
              fontSize: 9,
              fontWeight: 700,
              padding: '2px 6px',
              borderRadius: 4,
              textTransform: 'uppercase',
              letterSpacing: '0.06em',
              flexShrink: 0,
            }}
          >
            {entityType}
          </span>
        )}
        <span
          style={{
            fontSize: 13,
            fontWeight: 700,
            color: 'var(--text-primary)',
            wordBreak: 'break-word',
            lineHeight: 1.3,
          }}
        >
          {(props.name as string) ?? attrs.label ?? hoveredNodeId}
        </span>
      </div>

      {parent && <span style={{ fontSize: 12 }}>Collection · {graph.getNodeAttribute(parent, 'label')}</span>}
      {entityType === 'model' && <span style={{ fontSize: 12 }}>Used by {count} API{count === 1 ? '' : 's'}</span>}
      {/* URL path (requests only) */}
      {entityType === 'request' && (props.url as string) && (
        <div
          style={{
            fontFamily: 'var(--font-code)',
            fontSize: 10,
            color: 'var(--text-secondary)',
            background: 'var(--bg-hover)',
            border: '1px solid var(--border)',
            borderRadius: 4,
            padding: '3px 7px',
            wordBreak: 'break-all',
          }}
        >
          {props.url as string}
        </div>
      )}

      {/* Field count (models only) */}
      {entityType === 'model' && typeof props.fieldCount === 'number' && (
        <div style={{ fontSize: 11, color: 'var(--text-tertiary)' }}>
          {props.fieldCount} {props.fieldCount === 1 ? 'field' : 'fields'}
        </div>
      )}

      {/* Request count (collections only) */}
      {entityType === 'collection' && typeof props.requestCount === 'number' && (
        <div style={{ fontSize: 11, color: 'var(--text-tertiary)' }}>
          {props.requestCount} {props.requestCount === 1 ? 'request' : 'requests'}
        </div>
      )}

      {/* Connected edges */}
      {outEdges.length > 0 && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 3, marginTop: 2 }}>
          <div
            style={{
              fontSize: 9,
              color: 'var(--text-tertiary)',
              textTransform: 'uppercase',
              letterSpacing: '0.06em',
            }}
          >
            Connected
          </div>
          {outEdges.map(({ targetLabel, edgeType }, i) => (
            <div
              key={i}
              style={{
                fontSize: 11,
                color: 'var(--text-secondary)',
                display: 'flex',
                alignItems: 'center',
                gap: 4,
              }}
            >
              <span style={{ color: 'var(--text-tertiary)', flexShrink: 0 }}>→</span>
              <span
                style={{
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                  flexShrink: 1,
                  minWidth: 0,
                }}
              >
                {targetLabel}
              </span>
              {edgeType && EDGE_TYPE_LABELS[edgeType] && (
                <span
                  style={{
                    fontSize: 9,
                    color: 'var(--text-tertiary)',
                    background: 'var(--bg-hover)',
                    borderRadius: 3,
                    padding: '1px 4px',
                    flexShrink: 0,
                  }}
                >
                  {EDGE_TYPE_LABELS[edgeType]}
                </span>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Method badge sub-component
// ---------------------------------------------------------------------------

function MethodBadge({ method }: { method: string }) {
  const normalizedMethod = method.toUpperCase();
  const { methods } = useGraphTheme();
  const color = methods[normalizedMethod] ?? 'var(--text-tertiary)';
  const bg = `color-mix(in srgb, ${color} 10%, transparent)`;

  return (
    <span
      style={{
        background: bg,
        color,
        fontSize: 9,
        fontWeight: 700,
        padding: '2px 6px',
        borderRadius: 4,
        textTransform: 'uppercase',
        letterSpacing: '0.04em',
        flexShrink: 0,
      }}
    >
      {normalizedMethod}
    </span>
  );
}
