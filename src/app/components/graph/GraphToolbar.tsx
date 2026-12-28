'use client';

import { useGraphTheme } from '../../hooks/useGraphTheme';
import { getApiIndex } from '../../utils/graphImpact';

import { useCallback, useRef, useState } from 'react';
import type { CSSProperties, KeyboardEvent } from 'react';
import { Input, Flex, Tooltip } from 'antd';
import type { InputRef } from 'antd';
import {
  LeftOutlined,
  RightOutlined,
  HomeOutlined,
  ReloadOutlined,
  SearchOutlined,
  CloseOutlined,
  GroupOutlined,
  ZoomInOutlined,
  ZoomOutOutlined,
} from '@ant-design/icons';

import { useGraphStore } from '../../stores/graphStore';
import { searchNodes } from '../../utils/graphAlgorithms';
import type { SearchResult } from '../../utils/graphAlgorithms';
import { executeGraphQuery } from '../../utils/graphQueryEngine';
import type { QueryResult } from '../../utils/graphQueryEngine';
import type { SigmaControls } from '../../hooks/useSigma';
import type { ClusterInfo } from '../../utils/graphClustering';

// ---------------------------------------------------------------------------
// Styles
// ---------------------------------------------------------------------------

const TOOLBAR_REST: CSSProperties = {
  position: 'absolute',
  top: 12,
  left: 12,
  right: 60,
  zIndex: 20,
  display: 'flex',
  alignItems: 'center',
  gap: 4,
  flexWrap: 'wrap',
  padding: '6px 10px',
  borderRadius: 10,
  backdropFilter: 'blur(12px)',
  opacity: 1,
  transition: 'opacity 0.18s ease, background 0.18s ease',
  pointerEvents: 'auto',
};

const FILTER_DOT: CSSProperties = {
  display: 'inline-block',
  width: 7,
  height: 7,
  borderRadius: '50%',
  marginRight: 4,
  flexShrink: 0,
};

// ---------------------------------------------------------------------------
// Sub-components
// ---------------------------------------------------------------------------

function ResultDot({ entityType, method }: { entityType: string; method?: string }) {
  const { entities, methods } = useGraphTheme();
  let color: string = entities.request;
  if (entityType === 'collection') color = entities.collection;
  else if (entityType === 'model') color = entities.model;
  else if (method) color = methods[method.toUpperCase()] ?? entities.request;

  return <span style={{ ...FILTER_DOT, background: color }} />;
}

// ---------------------------------------------------------------------------
// Props
// ---------------------------------------------------------------------------

interface GraphToolbarProps {
  controls: SigmaControls;
  onQueryResult?: (result: QueryResult | null) => void;
}

// ---------------------------------------------------------------------------
// Component
// ---------------------------------------------------------------------------

export default function GraphToolbar({ controls, onQueryResult }: GraphToolbarProps) {
  const graph = useGraphStore((s) => s.graph);
  const searchQuery = useGraphStore((s) => s.searchQuery);
  const searchResults = useGraphStore((s) => s.searchResults);
  const showUnused = useGraphStore(s => s.showUnused);
  const unused = graph && getApiIndex(graph).unused;
  const activeSearchIndex = useGraphStore((s) => s.activeSearchIndex);
  const filters = useGraphStore((s) => s.filters);
  const selectionHistory = useGraphStore((s) => s.selectionHistory);
  const selectionHistoryIndex = useGraphStore((s) => s.selectionHistoryIndex);
  const clusterMode = useGraphStore((s) => s.clusterMode);
  const focused = useGraphStore(s => s.focusedClusterId);
  const clusters = useGraphStore((s) => s.clusters);

  const setSearchQuery = useGraphStore((s) => s.setSearchQuery);
  const setSearchResults = useGraphStore((s) => s.setSearchResults);
  const setActiveSearchIndex = useGraphStore((s) => s.setActiveSearchIndex);
  const updateFilter = useGraphStore((s) => s.updateFilter);
  const resetFilters = useGraphStore((s) => s.resetFilters);
  const navigateBack = useGraphStore((s) => s.navigateBack);
  const navigateForward = useGraphStore((s) => s.navigateForward);
  const { entities } = useGraphTheme();
  const graphTheme = useGraphStore((s) => s.graphTheme);
  const toggleGraphTheme = useGraphStore((s) => s.toggleGraphTheme);

  const [hovered, setHovered] = useState(false);
  const [dropdownOpen, setDropdownOpen] = useState(false);
  const [queryResult, setQueryResult] = useState<QueryResult | null>(null);
  const inputRef = useRef<InputRef>(null);

  // -------------------------------------------------------------------------
  // Search handlers
  // -------------------------------------------------------------------------

  const handleSearchChange = useCallback(
    (value: string) => {
      useGraphStore.getState().setBlastRadiusNodeIds(null);
      useGraphStore.getState().setSelectedNode(null);
      setSearchQuery(value);
      if (!graph || !value.trim()) {
        setSearchResults([]);
        setQueryResult(null);
        setActiveSearchIndex(0);
        setDropdownOpen(false);
        useGraphStore.getState().clearPath();
        useGraphStore.getState().setHighlightedNodeIds(null);
        onQueryResult?.(null);
        return;
      }

      // Try structured query first
      const qResult = executeGraphQuery(graph, value);
      if (qResult) {
        setQueryResult(qResult);
        setSearchResults([]);
        setActiveSearchIndex(0);
        setDropdownOpen(false);
        onQueryResult?.(qResult);
        return;
      }

      // No structured match -- fall back to fuzzy search
      setQueryResult(null);
      useGraphStore.getState().clearPath();
      useGraphStore.getState().setHighlightedNodeIds(null);
      onQueryResult?.(null);
      const results = searchNodes(graph, value).filter(r => showUnused || !unused?.has(r.nodeId));
      setSearchResults(results);
      setActiveSearchIndex(0);
      setDropdownOpen(results.length > 0);
    },
    [graph, showUnused, unused, setSearchQuery, setSearchResults, setActiveSearchIndex, onQueryResult],
  );

  const flyToResult = useCallback(
    (result: SearchResult) => {
      const store = useGraphStore.getState();
      if (store.clusterMode === 'focus') {
        store.setFocusedClusterId(null);
        store.setClusterMode('overview');
      }
      setDropdownOpen(false);
      controls.focusNode(result.nodeId);
    },
    [controls],
  );

  const cycleNext = useCallback(() => {
    if (searchResults.length === 0) return;
    const nextIndex = (activeSearchIndex + 1) % searchResults.length;
    setActiveSearchIndex(nextIndex);
    flyToResult(searchResults[nextIndex]);
  }, [searchResults, activeSearchIndex, setActiveSearchIndex, flyToResult]);

  const cyclePrev = useCallback(() => {
    if (searchResults.length === 0) return;
    const prevIndex = (activeSearchIndex - 1 + searchResults.length) % searchResults.length;
    setActiveSearchIndex(prevIndex);
    flyToResult(searchResults[prevIndex]);
  }, [searchResults, activeSearchIndex, setActiveSearchIndex, flyToResult]);

  const clearSearch = useCallback(() => {
    setSearchQuery('');
    setSearchResults([]);
    setQueryResult(null);
    setActiveSearchIndex(0);
    setDropdownOpen(false);
    useGraphStore.getState().clearPath();
    useGraphStore.getState().setHighlightedNodeIds(null);
    onQueryResult?.(null);
  }, [setSearchQuery, setSearchResults, setActiveSearchIndex, onQueryResult]);

  // -------------------------------------------------------------------------
  // Cluster handlers
  // -------------------------------------------------------------------------

  const handleClusterToggle = useCallback(() => {
    const { clusterMode: current } = useGraphStore.getState();
    if (current === 'focus') {
      useGraphStore.getState().setFocusedClusterId(null);
      controls.resetView();
    }
    if (current === 'overview') {
      useGraphStore.getState().setClusterMode('off');
    } else {
      useGraphStore.getState().setClusterMode('overview');
    }
  }, [controls]);

  const handleBackToOverview = useCallback(() => {
    useGraphStore.getState().setClusterMode('overview');
    useGraphStore.getState().setFocusedClusterId(null);
    controls.resetView();
  }, [controls]);

  const handleClusterSelect = useCallback(
    (clusterId: string) => {
      const { clusters: currentClusters } = useGraphStore.getState();
      const cluster = currentClusters.get(clusterId);
      if (!cluster) return;
      useGraphStore.getState().setFocusedClusterId(clusterId);
      useGraphStore.getState().setClusterMode('focus');
      controls.focusCluster(clusterId);
    },
    [controls],
  );

  const clusterOptions = [...clusters.values()]
    .filter(c => graph?.hasNode(c.id) && graph.getNodeAttribute(c.id, 'entity_type') === 'collection')
    .sort((a, b) => a.name.localeCompare(b.name)).map((c: ClusterInfo) => ({
    label: c.name,
    value: c.id,
  }));

  const handleKeyDown = useCallback(
    (e: KeyboardEvent<HTMLInputElement>) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        if (dropdownOpen && searchResults.length) {
          flyToResult(searchResults[activeSearchIndex]);
        } else if (e.shiftKey) {
          cyclePrev();
        } else {
          cycleNext();
        }
      } else if (e.key === 'Escape') {
        clearSearch();
        inputRef.current?.blur();
      }
    },
    [cycleNext, cyclePrev, clearSearch, dropdownOpen, searchResults, activeSearchIndex, flyToResult],
  );

  const handleResultClick = useCallback(
    (result: SearchResult, index: number) => {
      setActiveSearchIndex(index);
      flyToResult(result);
      setDropdownOpen(false);
    },
    [setActiveSearchIndex, flyToResult],
  );

  // -------------------------------------------------------------------------
  // Derived state
  // -------------------------------------------------------------------------

  const canBack = selectionHistoryIndex > 0;
  const canForward = selectionHistoryIndex < selectionHistory.length - 1;
  const matchLabel =
    searchResults.length > 0
      ? `${activeSearchIndex + 1} of ${searchResults.length}`
      : null;

  // -------------------------------------------------------------------------
  // Shared button style
  // -------------------------------------------------------------------------

  const iconBtnStyle: CSSProperties = {
    background: 'transparent',
    borderWidth: 1, borderStyle: 'solid',
    borderColor: 'var(--border)',
    color: 'var(--text-secondary)',
    borderRadius: 6,
    height: 28,
    minWidth: 26,
    padding: '0 6px',
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    fontSize: 12,
    cursor: 'pointer',
    flexShrink: 0,
  };

  const dividerStyle: CSSProperties = {
    width: 1,
    height: 20,
    background: 'var(--border-hover)',
    flexShrink: 0,
  };

  const filterBtnStyle = (active: boolean, color: string): CSSProperties => ({
    ...iconBtnStyle,
    color: active ? color : 'var(--text-tertiary)',
    borderColor: active ? `${color}55` : 'var(--border)',
    textDecoration: active ? 'none' : 'line-through',
    fontWeight: 600,
    fontSize: 11,
    letterSpacing: '0.02em',
  });

  // -------------------------------------------------------------------------
  // Render
  // -------------------------------------------------------------------------

  return (
    <div
      style={{
        ...TOOLBAR_REST,
        background: hovered ? 'var(--glass-popup)' : 'var(--glass-bar)',
        border: '1px solid var(--border)',
      }}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
    >
      <style>{'input[data-graph-search]::placeholder { color: currentColor; opacity: 0.62; }'}</style>
      {/* Search section */}
      <div style={{ position: 'relative', flex: '1 1 110px', minWidth: 100 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
          <Input
            aria-label="Search graph"
            ref={inputRef}
            data-graph-search
            size="small"
            prefix={<SearchOutlined style={{ color: 'currentColor', fontSize: 12 }} />}
            suffix={
              searchQuery ? (
                <CloseOutlined
                  style={{ color: 'var(--text-tertiary)', fontSize: 10, cursor: 'pointer' }}
                  onClick={clearSearch}
                />
              ) : null
            }
            placeholder="Search graph…"
            value={searchQuery}
            onChange={(e) => handleSearchChange(e.target.value)}
            onKeyDown={handleKeyDown}
            onFocus={() => searchResults.length > 0 && setDropdownOpen(true)}
            onBlur={() => setTimeout(() => setDropdownOpen(false), 150)}
            style={{
              width: '100%', minWidth: 0,
              background: 'var(--bg-tertiary)',
              border: '1px solid var(--border)',
              borderRadius: 6,
              color: 'var(--text-primary)',
              fontSize: 12,
              height: 28,
            }}
            variant="borderless"
          />
          {matchLabel && (
            <span style={{ color: 'var(--text-secondary)', fontSize: 11, whiteSpace: 'nowrap', flexShrink: 0 }}>
              {matchLabel}
            </span>
          )}
        </div>

        {/* Query result panel -- shown when a structured query matches */}
        {queryResult && searchQuery && (
          <div
            style={{
              position: 'absolute',
              top: 'calc(100% + 6px)',
              left: 0,
              right: 0,
              marginTop: 4,
              background: 'var(--bg-elevated)',
              border: '1px solid var(--border)',
              borderRadius: 8,
              padding: 10,
              zIndex: 30,
              backdropFilter: 'blur(12px)',
              maxWidth: 360,
            }}
          >
            <div style={{ fontSize: 12, fontWeight: 600, color: 'var(--warning)', marginBottom: 4 }}>
              {queryResult.title}
            </div>
            <div style={{ fontSize: 11, color: 'var(--text-secondary)', whiteSpace: 'pre-wrap', lineHeight: 1.5 }}>
              {queryResult.description}
            </div>
            {queryResult.highlightNodes.length > 0 && (
              <div style={{ fontSize: 10, color: 'var(--text-tertiary)', marginTop: 6 }}>
                {queryResult.highlightNodes.length} nodes highlighted
              </div>
            )}
          </div>
        )}

        {/* Search dropdown -- shown only for fuzzy results (no structured query match) */}
        {!queryResult && dropdownOpen && searchResults.length > 0 && (
          <div
            style={{
              position: 'absolute',
              top: 'calc(100% + 6px)',
              left: 0,
              right: 0,
              background: 'var(--bg-elevated)',
              border: '1px solid var(--border)',
              borderRadius: 8,
              backdropFilter: 'blur(12px)',
              minWidth: 285, maxHeight: 240,
              overflowY: 'auto',
              zIndex: 30,
            }}
          >
            {searchResults.slice(0, 20).map((result, i) => (
              <div
                key={result.nodeId}
                onMouseDown={() => handleResultClick(result, i)}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 8,
                  padding: '6px 10px',
                  cursor: 'pointer',
                  background: i === activeSearchIndex ? 'var(--bg-hover)' : 'transparent',
                  borderRadius: i === 0 ? '8px 8px 0 0' : i === searchResults.length - 1 ? '0 0 8px 8px' : 0,
                  fontSize: 12,
                  color: 'var(--text-primary)',
                  transition: 'background 0.1s',
                }}
              >
                <ResultDot entityType={result.entityType} method={graph?.getNodeAttribute(result.nodeId, 'properties')?.method} />
                <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', flex: 1 }}>
                  {result.label}
                </span>
                <span style={{ color: 'var(--text-tertiary)', fontSize: 10, flexShrink: 0, textTransform: 'uppercase' }}>
                  {result.entityType.slice(0, 1)}
                </span>
              </div>
            ))}
          </div>
        )}
      </div>

      <div style={dividerStyle} />

      {/* Transport controls */}
      <Flex align="center" gap={4} style={{ flexShrink: 0 }}>
        <button
          style={{ ...iconBtnStyle, opacity: canBack ? 1 : 0.35, cursor: canBack ? 'pointer' : 'not-allowed' }}
          onClick={canBack ? navigateBack : undefined}
          title="Navigate back"
        >
          <LeftOutlined style={{ fontSize: 11 }} />
        </button>

        <button
          style={iconBtnStyle}
          onClick={controls.resetView}
          title="Fit view"
        >
          <HomeOutlined style={{ fontSize: 11 }} />
        </button>

        <button
          style={{ ...iconBtnStyle, opacity: canForward ? 1 : 0.35, cursor: canForward ? 'pointer' : 'not-allowed' }}
          onClick={canForward ? navigateForward : undefined}
          title="Navigate forward"
        >
          <RightOutlined style={{ fontSize: 11 }} />
        </button>

        <button
          style={iconBtnStyle}
          onClick={controls.zoomIn}
          title="Zoom in"
        >
          <ZoomInOutlined style={{ fontSize: 11 }} />
        </button>

        <button
          style={iconBtnStyle}
          onClick={controls.zoomOut}
          title="Zoom out"
        >
          <ZoomOutOutlined style={{ fontSize: 11 }} />
        </button>

        <button
          style={iconBtnStyle}
          onClick={controls.restartLayout}
          title="Restart layout"
        >
          <ReloadOutlined style={{ fontSize: 11 }} />
        </button>
      </Flex>

      <div style={dividerStyle} />

      {/* Filter toggles */}
      <Flex align="center" gap={4} style={{ flexShrink: 0 }}>
        <button
          style={filterBtnStyle(filters.showCollections, entities.collection)}
          onClick={() => updateFilter('showCollections', !filters.showCollections)}
          title={filters.showCollections ? 'Hide collections' : 'Show collections'}
        >
          <span style={{ ...FILTER_DOT, borderRadius: 1, background: entities.collection, opacity: filters.showCollections ? 1 : 0.3 }} />
          C
        </button>

        <button
          style={filterBtnStyle(filters.showRequests, entities.request)}
          onClick={() => updateFilter('showRequests', !filters.showRequests)}
          title={filters.showRequests ? 'Hide requests' : 'Show requests'}
        >
          <span style={{ ...FILTER_DOT, background: entities.request, opacity: filters.showRequests ? 1 : 0.3 }} />
          R
        </button>

        <button
          style={filterBtnStyle(filters.showModels, entities.model)}
          onClick={() => updateFilter('showModels', !filters.showModels)}
          title={filters.showModels ? 'Hide models' : 'Show models'}
        >
          <span style={{ ...FILTER_DOT, borderRadius: 0, transform: 'rotate(45deg)', background: entities.model, opacity: filters.showModels ? 1 : 0.3 }} />
          M
        </button>

        {!!unused?.size && (
          <button
            aria-pressed={showUnused}
            title="Unreferenced models"
            style={{ ...iconBtnStyle, gap: 5, fontSize: 11, color: showUnused ? 'var(--info)' : iconBtnStyle.color }}
            onClick={() => {
              clearSearch();
              const store = useGraphStore.getState();
              store.setSelectedNode(null);
              store.setBlastRadiusNodeIds(null);
              store.setFocusedClusterId(null);
              store.setClusterMode('overview');
              if (!showUnused) updateFilter('showModels', true);
              useGraphStore.setState({ showUnused: !showUnused });
              controls.resetView();
            }}
          >
            Unreferenced <b>{unused.size}</b>
          </button>
        )}
        {(!filters.showCollections || !filters.showRequests || !filters.showModels) && (
          <button
            style={{ ...iconBtnStyle, color: 'var(--text-tertiary)', fontSize: 10 }}
            onClick={resetFilters}
            title="Reset all filters"
          >
            All
          </button>
        )}
      </Flex>

      <div style={dividerStyle} />

      {/* Theme toggle */}
      <Tooltip title={graphTheme === 'dark' ? 'Switch graph to light mode (T)' : 'Switch graph to dark mode (T)'}>
        <button
          onClick={toggleGraphTheme}
          style={{
            ...iconBtnStyle,
            fontSize: 13,
          }}
        >
          {graphTheme === 'dark' ? '☀' : '☾'}
        </button>
      </Tooltip>

      <div style={dividerStyle} />

      {/* Cluster controls */}
      <Flex align="center" gap={6} style={{ flexShrink: 0 }}>
        <Tooltip title={clusters.size === 0 ? 'Too few nodes to cluster' : (clusterMode === 'overview' ? 'Disable clustering' : 'Enable clustering')}>
          <button
            style={{
              ...iconBtnStyle,
              color: clusterMode !== 'off' ? 'var(--accent)' : 'var(--text-tertiary)',
              borderColor: clusterMode !== 'off' ? 'var(--accent-glow)' : 'var(--border)',
              opacity: clusters.size === 0 ? 0.35 : 1,
              cursor: clusters.size === 0 ? 'not-allowed' : 'pointer',
            }}
            onClick={clusters.size > 0 ? handleClusterToggle : undefined}
            aria-disabled={clusters.size === 0}
          >
            <GroupOutlined style={{ fontSize: 12 }} />
          </button>
        </Tooltip>

        {clusterMode === 'focus' && (
          <button
            style={{
              ...iconBtnStyle,
              color: 'var(--accent)',
              borderColor: 'var(--accent-glow)',
              padding: '0 8px',
              fontSize: 11,
            }}
            onClick={handleBackToOverview}
            title="Back to overview"
          >
            ← All
          </button>
        )}

        {clusterMode !== 'off' && clusterOptions.length > 0 && (
          <select
            aria-label="Jump to cluster"
            value={focused ?? ''}
            onChange={event => handleClusterSelect(event.target.value)}
            style={{
              ...iconBtnStyle, width: 119, display: 'block', fontSize: 12,
              background: 'var(--bg-surface)',
            }}
          >
            <option value="" disabled>Jump to cluster…</option>
            {clusterOptions.map(({ value, label }) => (
              <option key={value} value={value}>{label}</option>
            ))}
          </select>
        )}
      </Flex>
    </div>
  );
}
