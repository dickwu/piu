'use client';

import { useGraphTheme } from '../../hooks/useGraphTheme';
import { memo, useState } from 'react';
import { useGraphStore } from '../../stores/graphStore';

// ---------------------------------------------------------------------------
// Shared label style
// ---------------------------------------------------------------------------

const labelStyle = {
  fontSize: 11,
  color: 'inherit',
  fontFamily: 'var(--font-ui)',
  whiteSpace: 'nowrap' as const,
};

const sectionTitleStyle = {
  fontSize: 10,
  fontWeight: 600 as const,
  color: 'inherit',
  textTransform: 'uppercase' as const,
  letterSpacing: '0.06em',
  marginBottom: 2,
};

// ---------------------------------------------------------------------------
// Component
// ---------------------------------------------------------------------------

function MapLegendInner() {
  const [expanded, setExpanded] = useState(false);
  const graph = useGraphStore(s => s.graph);
  const { entities, methods, edges } = useGraphTheme();
  const nodeRows = [
    { color: entities.collection, label: 'collection' },
    ...Object.entries(methods).map(([label, color]) => ({ label, color })),
    { color: entities.model, label: 'model' },
  ];
  const edgeRows = [
    { color: edges['col-subcol'], label: 'collection nesting' },
    { color: edges['col-request'], thin: true, label: 'contains request' },
    { color: edges['req-reqModel'], label: 'request body model' },
    { color: edges['req-resModel'], label: 'response model' },
    { color: edges['model-inherits'], label: 'inherits' },
    { color: edges['model-mixin'], label: 'mixin' },
    { color: edges['model-fieldRef'], thin: true, label: 'field ref' },
  ];
  return (
    <div
      style={{
        position: 'absolute',
        bottom: 12,
        left: 12,
        background: 'var(--glass-popup)',
        color: 'var(--text-secondary)',
        zIndex: 6,
        border: '1px solid var(--border)',
        borderRadius: 6,
        padding: '8px 12px',
        backdropFilter: 'blur(4px)',
        pointerEvents: 'auto',
        display: 'flex',
        flexDirection: 'column',
        gap: 5,
      }}
    >
      <button onClick={() => setExpanded(!expanded)} aria-expanded={expanded}
        style={{ color: 'inherit', cursor: 'pointer', fontSize: 12, textAlign: 'left' }}>
        {graph?.order ?? 0} nodes · {graph?.size ?? 0} edges　{expanded ? '−' : '+'}
      </button>
      {expanded && <>
      {/* Node types */}
      <div style={sectionTitleStyle}>Nodes</div>
      {nodeRows.map((row) => (
        <div
          key={row.label}
          style={{ display: 'flex', alignItems: 'center', gap: 8 }}
        >
          <div
            style={{
              width: 10,
              height: 10,
              borderRadius: methods[row.label] ? '50%' : 1,
              transform: row.label === 'model' ? 'rotate(45deg)' : undefined,
              background: row.color,
              flexShrink: 0,
              marginLeft: 7,
            }}
          />
          <span style={labelStyle}>{row.label}</span>
        </div>
      ))}

      {/* Separator */}
      <div
        style={{
          borderTop: '1px solid var(--border)',
          margin: '2px 0',
        }}
      />

      {/* Edge types */}
      <div style={sectionTitleStyle}>Edges</div>
      {edgeRows.map((row) => (
        <div
          key={row.label}
          style={{ display: 'flex', alignItems: 'center', gap: 8 }}
        >
          <div style={{ width: 24, display: 'flex', alignItems: 'center', flexShrink: 0 }}>
            <div
              style={{
                width: '100%',
                borderTopStyle: 'solid',
                borderTopWidth: row.thin ? 1 : 2,
                borderTopColor: row.color,
              }}
            />
          </div>
          <span style={labelStyle}>{row.label}</span>
        </div>
      ))}
      <span style={{fontSize: 11}}>Shift + click · Trace path</span>
      <span style={{fontSize: 11}}>Alt + click · Blast radius</span>
      </>}
    </div>
  );
}

export const MapLegend = memo(MapLegendInner);
