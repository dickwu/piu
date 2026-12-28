import { getApiIndex } from '../utils/graphImpact'
import { useCallback, useEffect, useRef, type RefObject } from 'react'
import Sigma from 'sigma'
import type { NodeReducer, EdgeReducer } from 'sigma/types'
import { invoke } from '@tauri-apps/api/core'
import { useGraphStore } from '../stores/graphStore'
import { ANIMATION_CONFIG, CAMERA } from '../utils/graphConstants'
import { graphPrimitives, graphStyles } from '../utils/graphSigmaStyles'
import { getGraphTheme } from '../utils/graphThemeConfig'
import { extractPositionsForSave } from '../utils/graphDataTransform'
import { computeClusters } from '../utils/graphClustering'
import { blastRadius, traceConnection } from '../utils/graphAlgorithms'
import { runLayout } from '../utils/graphLayout'

export interface SigmaControls {
  zoomIn: () => void
  zoomOut: () => void
  resetView: () => void
  focusNode: (nodeId: string) => void
  focusCluster: (clusterId: string) => void
  restartLayout: () => void
  sigmaRef: RefObject<Sigma | null>
}

const state = useGraphStore.getState
type State = ReturnType<typeof state>

function visible(s: State, id: string) {
  if (s.visibleNodeIds && !s.visibleNodeIds.has(id)) return false
  if (!s.showUnused && s.graph && getApiIndex(s.graph).unused.has(id)) return false
  if (s.impact?.nodes.has(id) || s.pathNodeIds.has(id) || s.blastRadiusNodeIds?.has(id)) return true
  return s.clusterMode !== 'focus' || !s.focusedClusterId || s.clusters.get(s.focusedClusterId)?.nodeIds.has(id)
}

const nodeReducer: NodeReducer = (id, _display, attrs, _node, _stage, graph) => {
  const s = state()
  if (!visible(s, id)) return { visibility: 'hidden' }
  const selected = s.selectedNode?.nodeId
  const hovered = s.hoveredNodeId
  const active = id === selected || (!selected && id === hovered)
  const path = s.pathNodeIds.has(id)
  const blast = s.blastRadiusNodeIds?.has(id)
  const found = s.highlightedNodeIds?.has(id)
  const tracing = s.pathNodeIds.size || s.blastRadiusNodeIds || s.highlightedNodeIds
  const neighbor = !tracing && (selected ? s.impact?.nodes.has(id) : hovered && graph.areNeighbors(hovered, id))
  const bright = active || path || blast || found || neighbor
  const muted = !bright && !!(selected || hovered || tracing)
  const depth = active ? 'selected' : bright ? 'topNodes' : muted ? 'mutedNodes' : 'nodes'
  const theme = getGraphTheme(s.graphTheme)
  const collection = attrs.entity_type === 'collection'
  const model = attrs.entity_type === 'model'
  const count = model && s.graph ? getApiIndex(s.graph).owners.get(id)?.size : undefined
  const dedicated = count === 1
  if (dedicated && (!bright || (s.selectedNode?.entityType === 'collection' && !tracing)) && !s.detailZoom && s.filters.showRequests) return { visibility: 'hidden' }
  const method = String(attrs.properties?.method ?? 'GET').toUpperCase()
  const base = collection ? theme.entities.collection : model ? theme.entities.model
    : theme.methods[method] ?? theme.entities.request
  const color = path ? theme.accent : blast ? theme.blast : found ? theme.found : base
  const size = collection ? 8 + 3 * attrs.centrality : dedicated ? 2.5 : model ?
    (count ? Math.min(8, 4 + Math.log2(count) * 0.6) : 3) : 4
  const anim = s.animatedNodes.get(id)
  let scale = active ? 1.45 : bright ? 1.14 : muted ? 0.78 : 1
  if (anim) {
    const config = ANIMATION_CONFIG[anim.type]
    const t = Math.min(1, (Date.now() - anim.startTime) / config.duration)
    if (anim.type === 'focus') {
      if (active) scale -= 0.45 * (1 - t) ** 3
    } else {
      scale *= 1 + 0.3 * Math.sin(t * Math.PI * 2 * config.oscillation) * (1 - t)
    }
  }
  return {
    ...(!tracing && s.impact?.positions.get(id)),
    color, size: size * scale, opacity: muted ? 0.09 : dedicated && !bright ? 0.68 : 1,
    depth, labelDepth: depth, zIndex: id === hovered ? 5 : id === selected ? 4 : bright ? 3 : collection ? 2 : 1,
    backdropVisibility: active ? 'visible' : 'hidden',
    highlighted: active,
  }
}

const edgeReducer: EdgeReducer = (edge, _display, attrs, _edge, _stage, graph) => {
  const s = state()
  const [a, b] = graph.extremities(edge)
  if (!s.visibleEdgeTypes.has(attrs.edge_type) || !visible(s, a) || !visible(s, b)) return { visibility: 'hidden' }
  const selected = s.selectedNode?.nodeId
  const largeImpact = selected && (s.impact?.nodes.size ?? 0) > 50
  const hover = s.hoveredNodeId
  const hit = (id: string) => s.highlightedNodeIds?.has(id) || s.blastRadiusNodeIds?.has(id)
  const start = s.pathOrder.get(a)
  const end = s.pathOrder.get(b)
  const path = start !== undefined && end !== undefined && Math.abs(start - end) === 1
  const tracing = s.pathNodeIds.size || s.highlightedNodeIds || s.blastRadiusNodeIds
  const bright = path || (hit(a) && hit(b)) || (!tracing && (selected ? s.impact?.edges.has(edge) : a === hover || b === hover))
  const muted = !bright && !!(tracing || selected || hover)
  const contains = attrs.edge_type === 'col-request'
  if (!bright && (!contains || muted)) {
    const short = s.detailZoom && s.graph && getApiIndex(s.graph).owners.get(b)?.size === 1
    if (muted || !short) return { visibility: 'hidden' }
  }
  if (!contains && !s.detailZoom && !tracing && s.selectedNode?.entityType === 'collection') return { visibility: 'hidden' }
  const theme = getGraphTheme(s.graphTheme)
  const color = contains && bright ? theme.entities.collection : theme.edges[attrs.edge_type as keyof typeof theme.edges] ?? attrs.color
  return {
    color: path ? theme.accent : bright && s.blastRadiusNodeIds ? theme.blast : color,
    size: bright && !largeImpact ? 2 : 0.8,
    opacity: bright ? (largeImpact ? 0.64 : contains && a === hover ? 0.2 : 0.98) : contains ? 0.22 : 0.65,
    depth: bright ? 'topEdges' : muted ? 'mutedEdges' : 'edges', zIndex: path ? 2 : bright ? 1 : 0,
  }
}

// Measure the requested bounds at ratio 1 with Sigma's actual projection.
// Camera positions are framed coordinates, not raw Graphology positions.
function fit(sigma: Sigma, ids: Iterable<string>, duration: number, horizontalMargin = 58, panel = 0) {
  const graph = sigma.getGraph()
  const { width, height } = sigma.getDimensions()
  const impact = state().impact
  const positions = panel && ids === impact?.nodes ? impact.positions : undefined
  let left = Infinity, right = -Infinity, top = Infinity, bottom = -Infinity
  for (const id of ids) {
    if (!graph.hasNode(id)) continue
    const { x, y } = positions?.get(id) ?? graph.getNodeAttributes(id)
    left = Math.min(left, x)
    right = Math.max(right, x)
    top = Math.min(top, y)
    bottom = Math.max(bottom, y)
  }
  if (!Number.isFinite(left)) return
  const center = sigma.graphToFramedGraph({ x: (left + right) / 2, y: (top + bottom) / 2 })
  const cameraState = { ...center, ratio: 1, angle: 0 }
  const corner = sigma.graphToViewport({ x: right, y: bottom }, { cameraState })
  const ratio = Math.max(panel ? 0.085 : CAMERA.focusRatio,
    Math.abs(2 * corner.x - width) / Math.max(1, width - panel - 2 * horizontalMargin),
    Math.abs(2 * corner.y - height) / Math.max(1, height - 190))
  const target = { ...cameraState, ratio }
  if (panel) {
    const offset = sigma.viewportToFramedGraph({ x: (width + panel) / 2, y: height / 2 }, { cameraState: target })
    target.x = offset.x
  }
  if (duration) void sigma.getCamera().animate(target, { duration })
  else sigma.getCamera().setState(target)
}

export function useSigmaGraph(containerRef: RefObject<HTMLDivElement | null>, projectId: string | null): SigmaControls {
  const sigmaRef = useRef<Sigma | null>(null)
  const cancel = useRef<(() => void) | null>(null)
  const graph = useGraphStore(s => s.graph)
  const theme = useGraphStore(s => s.graphTheme)
  const animatedNodes = useGraphStore(s => s.animatedNodes)
  const selected = useGraphStore(s => s.selectedNode)
  const hovered = useGraphStore(s => s.hoveredNodeId)
  const nodes = useGraphStore(s => s.visibleNodeIds)
  const edges = useGraphStore(s => s.visibleEdgeTypes)
  const path = useGraphStore(s => s.pathNodeIds)
  const hits = useGraphStore(s => s.highlightedNodeIds)
  const blast = useGraphStore(s => s.blastRadiusNodeIds)
  const historyIndex = useGraphStore(s => s.selectionHistoryIndex)
  const mode = useGraphStore(s => s.clusterMode)
  const showUnused = useGraphStore(s => s.showUnused)
  const detailZoom = useGraphStore(s => s.detailZoom)
  const focused = useGraphStore(s => s.focusedClusterId)

  const resetView = useCallback(() => {
    const sigma = sigmaRef.current
    if (sigma) fit(sigma, sigma.getGraph().filterNodes(id => !!visible(state(), id)), CAMERA.resetDuration)
  }, [])

  const layout = useCallback((restart: boolean) => {
    const sigma = sigmaRef.current
    if (!sigma || !graph) return
    cancel.current?.()
    state().setGraphError(null)
    state().setComputing(true)
    const save = restart || !graph.getAttribute('layoutCached')
    const finish = (error?: unknown) => {
      try {
        if (error) throw error
        state().setClusters(computeClusters(graph))
        sigma.refresh()
        fit(sigma, graph.filterNodes(id => !!visible(state(), id)), restart ? CAMERA.resetDuration : 0)
        if (save && projectId) {
          invoke('save_graph_positions', { positions: extractPositionsForSave(graph) })
            .catch(err => console.warn('Could not cache graph positions', err))
        }
      } catch (err) {
        state().setGraphError(String(err))
      } finally {
        state().setComputing(false)
      }
    }
    try {
      cancel.current = runLayout(graph, restart, finish)
    } catch (err) {
      finish(err)
    }
  }, [graph, projectId])

  useEffect(() => {
    const container = containerRef.current
    if (!container || !graph?.order || graph !== state().graph) return
    let sigma: Sigma
    try {
      sigma = new Sigma(graph, container, {
        primitives: graphPrimitives(), styles: graphStyles(state().graphTheme),
        nodeReducer, edgeReducer,
        settings: {
          renderLabels: false,
          labelPixelSnapping: true, antialiasNodes: true, antialiasEdges: true,
          minEdgeThickness: 0.7, nodePickingPadding: 2, stagePadding: 0, itemSizesReference: 'screen',
          minCameraRatio: CAMERA.minRatio, maxCameraRatio: CAMERA.maxRatio,
          allowInvalidContainer: true,
        },
      })
    } catch (err) {
      container.replaceChildren()
      state().setGraphError(String(err))
      state().setComputing(false)
      return
    }
    sigmaRef.current = sigma
    const updateZoom = () => {
      const detailZoom = graph.order < 60 || sigma.getCamera().ratio < 0.32
      if (state().detailZoom !== detailZoom) useGraphStore.setState({ detailZoom })
    }
    sigma.getCamera().on('updated', updateZoom)
    updateZoom()
    sigma.on('clickNode', ({ node, event }) => {
      const s = state()
      const source = s.selectedNode?.nodeId
      s.clearPath()
      s.setBlastRadiusNodeIds(null)
      s.setHighlightedNodeIds(null)
      if (event.original.shiftKey && source && source !== node) {
        const route = traceConnection(graph, source, node)
        if (route) {
          s.setPathNodeIds(new Set(route))
          s.triggerNodeAnimation(route, 'pulse')
        }
      } else if (event.original.altKey) {
        const affected = blastRadius(graph, node)
        s.setBlastRadiusNodeIds(affected)
        s.triggerNodeAnimation([...affected], 'ripple')
      }
      s.setHoveredNodeId(null)
      const attrs = graph.getNodeAttributes(node)
      s.setSelectedNode({ nodeId: node, entityId: attrs.entity_id, entityType: attrs.entity_type })
      s.pushSelection(node)
    })
    sigma.on('clickStage', () => {
      state().setHoveredNodeId(null)
      const wasFocused = state().selectedNode || state().clusterMode === 'focus'
      state().setSelectedNode(null)
      if (state().clusterMode === 'focus') {
        state().setClusterMode('overview')
        state().setFocusedClusterId(null)
      }
      if (wasFocused) resetView()
      state().clearPath()
      state().setBlastRadiusNodeIds(null)
      state().setHighlightedNodeIds(null)
    })
    sigma.on('enterNode', ({ node }) => {
      state().setHoveredNodeId(node)
      state().triggerNodeAnimation([node], 'focus')
    })
    sigma.on('leaveNode', () => state().setHoveredNodeId(null))
    layout(false)
    return () => {
      cancel.current?.()
      sigmaRef.current = null
      sigma.getCamera().off('updated', updateZoom)
      sigma.kill()
    }
  }, [graph, containerRef, layout, resetView])

  useEffect(() => {
    sigmaRef.current?.setStyles(graphStyles(theme))
  }, [theme])

  useEffect(() => {
    sigmaRef.current?.refresh()
  }, [selected, hovered, nodes, edges, path, hits, blast, mode, focused, showUnused, detailZoom])

  useEffect(() => {
    if (!animatedNodes.size) return
    const partialGraph = { nodes: [...animatedNodes.keys()].filter(id => graph?.hasNode(id)) }
    let frame = 0
    const tick = () => {
      sigmaRef.current?.refresh({ partialGraph })
      frame = requestAnimationFrame(tick)
    }
    frame = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(frame)
  }, [animatedNodes, graph])

  const focusNode = useCallback((id: string) => {
    if (!graph?.hasNode(id)) return
    const s = state()
    if (s.selectedNode?.nodeId === id) {
      s.setSelectedNode({ ...s.selectedNode })
      return
    }
    s.pushSelection(id)
  }, [graph])

  useEffect(() => {
    const s = state()
    const id = s.selectionHistory[historyIndex]
    if (!id || !graph?.hasNode(id) || s.selectedNode?.nodeId === id) return
    const attrs = graph.getNodeAttributes(id)
    s.clearPath()
    s.setBlastRadiusNodeIds(null)
    s.setHighlightedNodeIds(null)
    s.setHoveredNodeId(null)
    if (getApiIndex(graph).unused.has(id)) useGraphStore.setState({ showUnused: true })
    s.setSelectedNode({ nodeId: id, entityId: attrs.entity_id, entityType: attrs.entity_type })
  }, [historyIndex, graph])

  useEffect(() => {
    const sigma = sigmaRef.current
    if (!sigma || !selected || !graph || state().graph !== graph) return
    const s = state()
    const ids = s.pathNodeIds.size ? s.pathNodeIds : s.blastRadiusNodeIds ?? s.impact?.nodes
    if (ids) fit(sigma, ids, CAMERA.focusDuration, ids.size > 40 ? 52 : 85, Math.min(314, sigma.getDimensions().width / 2))
  }, [selected, graph])

  return {
    sigmaRef, resetView, focusNode,
    zoomIn: () => sigmaRef.current?.getCamera().zoomIn({ duration: CAMERA.zoomDuration }),
    zoomOut: () => sigmaRef.current?.getCamera().zoomOut({ duration: CAMERA.zoomDuration }),
    restartLayout: () => layout(true),
    focusCluster: id => {
      state().setSelectedNode(null)
      state().clearPath()
      state().setBlastRadiusNodeIds(null)
      state().setHighlightedNodeIds(null)
      const cluster = state().clusters.get(id)
      if (cluster && sigmaRef.current) fit(sigmaRef.current, cluster.nodeIds, CAMERA.focusDuration, 100)
    },
  }
}
