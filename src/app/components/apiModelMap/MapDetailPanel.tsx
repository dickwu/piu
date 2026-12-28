'use client';

import type Graph from 'graphology';
import { useGraphTheme } from '../../hooks/useGraphTheme';
import { getApiIndex } from '../../utils/graphImpact';

import { Button, Flex, Tag } from 'antd';
import { CloseOutlined, EditOutlined, DeleteOutlined, SendOutlined } from '@ant-design/icons';
import type {
  CollectionNodeData,
  RequestNodeData,
  ModelNodeData,
} from '../../utils/apiModelMapLayout';


/**
 * Extract the raw entity ID from a graph node ID.
 * e.g. "model:abc123" → "abc123", "col:xyz" → "xyz"
 */
function extractEntityId(nodeId: string): string {
  const colonIdx = nodeId.indexOf(':');
  return colonIdx === -1 ? nodeId : nodeId.slice(colonIdx + 1);
}

export interface MapDetailPanelProps {
  graph?: Graph;
  onFocusNode?: (id: string) => void;
  nodeType: 'collection' | 'request' | 'model';
  nodeData: CollectionNodeData | RequestNodeData | ModelNodeData;
  /** React Flow node ID (e.g. "model:abc123"). Required for model edit/delete. */
  nodeId?: string;
  onClose: () => void;
  onEditModel?: (modelId: string) => void;
  onDeleteModel?: (modelId: string) => void;
  onOpenRequest?: (requestId: string) => void;
}

const panelStyle: React.CSSProperties = {
  position: 'absolute',
  right: 16,
  top: 78,
  width: 290,
  background: 'var(--glass-popup)',
  border: '1px solid var(--border)',
  borderRadius: 10,
  padding: 16,
  zIndex: 10,
  boxShadow: '0 8px 32px var(--shadow-popup)',
  backdropFilter: 'blur(8px)',
  maxHeight: 'calc(100% - 94px)',
  overflowY: 'auto',
  display: 'flex',
  flexDirection: 'column',
  gap: 12,
  fontFamily: 'var(--font-ui)',
};

const labelStyle: React.CSSProperties = {
  fontSize: 10,
  color: 'var(--text-tertiary)',
  textTransform: 'uppercase',
  letterSpacing: '0.06em',
  marginBottom: 3,
};

const valueStyle: React.CSSProperties = {
  fontSize: 12,
  color: 'var(--text-secondary)',
};

function CollectionDetail({ data }: { data: CollectionNodeData }) {
  return (
    <>
      <div>
        <div style={labelStyle}>Collection</div>
        <div
          style={{
            fontSize: 14,
            fontWeight: 700,
            color: 'var(--text-primary)',
            wordBreak: 'break-word',
          }}
        >
          {data.name}
        </div>
      </div>

      {data.pathPrefix && (
        <div>
          <div style={labelStyle}>Path Prefix</div>
          <Tag
            style={{
              fontFamily: 'var(--font-code)',
              fontSize: 11,
              background: 'var(--bg-hover)',
              border: '1px solid var(--border)',
              color: 'var(--text-secondary)',
              borderRadius: 4,
            }}
          >
            {data.pathPrefix}
          </Tag>
        </div>
      )}

      <div>
        <div style={labelStyle}>Requests</div>
        <div style={valueStyle}>
          {data.requestCount} {data.requestCount === 1 ? 'request' : 'requests'}
        </div>
      </div>
    </>
  );
}

function RequestDetail({ data, onOpen }: { data: RequestNodeData; onOpen?: () => void }) {
  const normalizedMethod = data.method.toUpperCase();
  const { methods } = useGraphTheme();
  const methodColor = methods[normalizedMethod] ?? 'var(--text-tertiary)';
  const methodBg = `color-mix(in srgb, ${methodColor} 10%, transparent)`;

  // description may be present as an optional extra field on the node data
  const description =
    typeof (data as Record<string, unknown>).description === 'string'
      ? (data as Record<string, unknown>).description as string
      : null;

  return (
    <>
      <div>
        <div style={labelStyle}>Request</div>
        <Flex align="center" gap={8} style={{ flexWrap: 'wrap' }}>
          <span
            style={{
              background: methodBg,
              color: methodColor,
              fontSize: 10,
              fontWeight: 700,
              fontFamily: 'var(--font-ui)',
              padding: '2px 7px',
              borderRadius: 4,
              letterSpacing: '0.04em',
              textTransform: 'uppercase',
              flexShrink: 0,
            }}
          >
            {normalizedMethod}
          </span>
          <span
            style={{
              fontSize: 14,
              fontWeight: 700,
              color: 'var(--text-primary)',
              wordBreak: 'break-word',
            }}
          >
            {data.name}
          </span>
        </Flex>
      </div>

      {data.url && (
        <div>
          <div style={labelStyle}>URL Path</div>
          <div
            style={{
              fontFamily: 'var(--font-code)',
              fontSize: 11,
              color: 'var(--text-secondary)',
              wordBreak: 'break-all',
              background: 'var(--bg-hover)',
              border: '1px solid var(--border)',
              borderRadius: 4,
              padding: '4px 8px',
            }}
          >
            {data.url}
          </div>
        </div>
      )}

      {description && (
        <div>
          <div style={labelStyle}>Description</div>
          <div
            style={{
              fontSize: 12,
              color: 'var(--text-secondary)',
              lineHeight: 1.5,
              wordBreak: 'break-word',
            }}
          >
            {description}
          </div>
        </div>
      )}

      {onOpen && (
        <Button
          size="small"
          type="primary"
          icon={<SendOutlined />}
          onClick={onOpen}
          block
        >
          Open in Editor
        </Button>
      )}
    </>
  );
}

function ModelDetail({
  data,
  modelId,
  onEdit,
  onDelete,
}: {
  data: ModelNodeData;
  modelId: string | null;
  onEdit?: (id: string) => void;
  onDelete?: (id: string) => void;
}) {
  // description may be present as an optional extra field on the node data
  const description =
    typeof (data as Record<string, unknown>).description === 'string'
      ? (data as Record<string, unknown>).description as string
      : null;

  const handleDelete = () => {
    if (!modelId || !onDelete) return;
    onDelete(modelId);
  };

  return (
    <>
      <div>
        <div style={labelStyle}>Model</div>
        <div
          style={{
            fontSize: 14,
            fontWeight: 700,
            color: 'var(--text-primary)',
            wordBreak: 'break-word',
          }}
        >
          {data.name}
        </div>
      </div>

      {description && (
        <div>
          <div style={labelStyle}>Description</div>
          <div
            style={{
              fontSize: 12,
              color: 'var(--text-secondary)',
              lineHeight: 1.5,
              wordBreak: 'break-word',
            }}
          >
            {description}
          </div>
        </div>
      )}

      <div>
        <div style={labelStyle}>Fields ({data.fieldCount})</div>
        {data.fieldPreview.length > 0 ? (
          <Flex
            vertical
            style={{
              background: 'var(--bg-hover)',
              border: '1px solid var(--border)',
              borderRadius: 6,
              overflow: 'hidden',
            }}
          >
            {data.fieldPreview.map((field, idx) => (
              <Flex
                key={field.name}
                justify="space-between"
                align="baseline"
                style={{
                  padding: '5px 10px',
                  borderTop: idx === 0 ? 'none' : '1px solid var(--border)',
                  gap: 8,
                }}
              >
                <span
                  style={{
                    fontFamily: 'var(--font-code)',
                    fontSize: 11,
                    color: field.required ? 'var(--text-primary)' : 'var(--text-secondary)',
                    fontWeight: field.required ? 600 : 400,
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                    flexShrink: 1,
                    minWidth: 0,
                  }}
                  title={field.name}
                >
                  {field.required ? `${field.name}*` : field.name}
                </span>
                <span
                  style={{
                    fontFamily: 'var(--font-code)',
                    fontSize: 10,
                    color: 'var(--text-tertiary)',
                    flexShrink: 0,
                  }}
                >
                  {field.type}
                </span>
              </Flex>
            ))}
          </Flex>
        ) : (
          <div style={{ fontSize: 12, color: 'var(--text-tertiary)', fontStyle: 'italic' }}>
            No fields defined
          </div>
        )}
      </div>

      {(onEdit || onDelete) && modelId && (
        <Flex gap={8}>
          {onEdit && (
            <Button
              size="small"
              icon={<EditOutlined />}
              onClick={() => onEdit(modelId)}
              style={{ flex: 1 }}
            >
              Edit
            </Button>
          )}
          {onDelete && (
            <Button
              size="small"
              danger
              icon={<DeleteOutlined />}
              onClick={handleDelete}
              style={{ flex: 1 }}
            >
              Delete
            </Button>
          )}
        </Flex>
      )}
    </>
  );
}

function Relationships({ graph, id, focus }: { graph: Graph; id: string; focus: (id: string) => void }) {
  const { methods } = useGraphTheme();
  const { parents, models, owners } = getApiIndex(graph);
  const parent = parents.get(id);
  const endpoints = owners.get(id);
  const related = endpoints ?? models.get(id);
  if (!related) return null;
  return (
    <div style={{ paddingRight: 15 }}>
      {parent && <div style={labelStyle}>{graph.getNodeAttribute(parent, 'label')}</div>}
      <div style={{ fontWeight: 600, fontSize: 13, marginBottom: 6 }}>
        {endpoints ? 'Impact · ' + endpoints.size + (endpoints.size === 1 ? ' endpoint' : ' endpoints')
          : 'Models · ' + related.size}
      </div>
      <div style={{ maxHeight: 195, overflowY: 'auto' }}>
        {[...related].map(key => {
          const { label, properties } = graph.getNodeAttributes(key);
          const collection = parents.get(key);
          const roles = graph.outEdges(id, key).map(edge =>
            graph.getEdgeAttribute(edge, 'edge_type') === 'req-reqModel' ? 'Input' : 'Output');
          return (
            <button key={key} onClick={() => focus(key)} style={{
              display: 'block', width: '100%', padding: '6px 0', textAlign: 'left', cursor: 'pointer',
              borderTop: '1px solid var(--border)', fontSize: 12, overflowWrap: 'anywhere', color: 'var(--text-secondary)',
            }}>
              {endpoints ? <>
                {collection && <div style={labelStyle}>{graph.getNodeAttribute(collection, 'label')}</div>}
                <b style={{ color: methods[properties.method] }}>{properties.method} </b>{properties.url || label}
              </> : <>
                <div style={labelStyle}>{roles.join(' / ') || 'Indirect'} · {owners.get(key)?.size === 1 ? 'Dedicated' : 'Shared'}</div>
                {label}
              </>}
            </button>
          );
        })}
      </div>
    </div>
  );
}

export function MapDetailPanel({
  graph, onFocusNode,
  nodeType,
  nodeData,
  nodeId,
  onClose,
  onEditModel,
  onDeleteModel,
  onOpenRequest,
}: MapDetailPanelProps) {
  const entityId = nodeId ? extractEntityId(nodeId) : null;

  return (
    <div style={panelStyle}>
      {/* Close button */}
      <Button
        type="text"
        size="small"
        icon={<CloseOutlined />}
        onClick={onClose}
        style={{
          position: 'absolute',
          top: 10,
          right: 10,
          color: 'var(--text-tertiary)',
          width: 24,
          height: 24,
          minWidth: 24,
          padding: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      />

      {graph && nodeId && onFocusNode && <Relationships key={nodeId} graph={graph} id={nodeId} focus={onFocusNode} />}
      {nodeType === 'collection' && (
        <CollectionDetail data={nodeData as CollectionNodeData} />
      )}

      {nodeType === 'request' && (
        <RequestDetail
          data={nodeData as RequestNodeData}
          onOpen={onOpenRequest && entityId ? () => onOpenRequest(entityId) : undefined}
        />
      )}

      {nodeType === 'model' && (
        <ModelDetail
          data={nodeData as ModelNodeData}
          modelId={entityId}
          onEdit={onEditModel}
          onDelete={onDeleteModel}
        />
      )}
    </div>
  );
}
