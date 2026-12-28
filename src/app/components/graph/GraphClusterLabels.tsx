'use client';

import { useEffect, useState, type RefObject } from 'react';
import type Sigma from 'sigma';
import { useGraphStore } from '../../stores/graphStore';
import { getApiIndex } from '../../utils/graphImpact';
import { useGraphTheme } from '../../hooks/useGraphTheme';

interface Caption {
  id: string;
  text: string;
  x: number;
  y: number;
  width: number;
  method?: string;
  hub: boolean;
}

export default function GraphClusterLabels({ sigmaRef }: { sigmaRef: RefObject<Sigma | null> }) {
  const clusters = useGraphStore(s => s.clusters);
  const theme = useGraphTheme();
  const [labels, setLabels] = useState<Caption[]>([]);

  useEffect(() => {
    const sigma = sigmaRef.current;
    if (!sigma) return;
    const graph = sigma.getGraph();
    const { owners, unused, parents } = getApiIndex(graph);
    const shared = [...owners.keys()].filter(id => owners.get(id)!.size > 1);
    const centerNode = (ids: string[]) => {
      const center = { x: 0, y: 0 };
      for (const id of ids) {
        const { x, y } = graph.getNodeAttributes(id);
        center.x += x / ids.length;
        center.y += y / ids.length;
      }
      const distance = (id: string) => {
        const { x, y } = graph.getNodeAttributes(id);
        return Math.hypot(x - center.x, y - center.y);
      };
      return ids.sort((a, b) => distance(a) - distance(b))[0];
    };
    const sharedHub = centerNode(shared);
    const unusedHub = centerNode([...unused]);
    const update = () => {
      const s = useGraphStore.getState();
      const ratio = sigma.getCamera().ratio;
      const focus = s.pathNodeIds.size ? s.pathNodeIds : s.blastRadiusNodeIds ?? s.highlightedNodeIds ?? s.impact?.nodes;
      const { width, height } = sigma.getDimensions();
      const right = width - (s.selectedNode ? 312 : 0);
      const next: Caption[] = [];
      const place = (id: string, text: string, hub: boolean, method?: string) => {
        const data = sigma.getNodeDisplayData(id);
        if (!data || data.visibility === 'hidden') return;
        const point = sigma.framedGraphToViewport(data);
        const w = Math.min(hub ? 185 : 265, 18 + text.length * 7 + (method ? method.length * 8 + 6 : 0));
        const x = Math.max(w / 2 + 6, Math.min(right - w / 2 - 6, point.x));
        if (point.x < 0 || point.x > right || point.y < 55 || point.y > height) return;
        for (const side of method && focus ? [-1, 1] : [1, -1]) {
          const y = point.y + side * (sigma.scaleSize(data.size) + 17);
          if (y < 73 || y > height - 22 || (x < 220 && y > height - 60)) continue;
          if (next.some(p => Math.abs(x - p.x) < (w + p.width) / 2 + 8 && Math.abs(y - p.y) < 29)) continue;
          next.push({ id, x, y, width: w, text, hub, method });
          break;
        }
      };
      const affected = new Map<string, number>();
      if (s.selectedNode?.entityType === 'model' && focus === s.impact?.nodes) {
        for (const request of owners.get(s.selectedNode.nodeId) ?? []) {
          const parent = parents.get(request);
          if (parent) affected.set(parent, (affected.get(parent) ?? 0) + 1);
        }
      }
      const ids = focus ? [...focus] : graph.nodes();
      const priority = (id: string) => id === s.selectedNode?.nodeId ? 0 :
        graph.getNodeAttribute(id, 'entity_type') === 'collection' ? 1 : owners.has(id) ? 3 : 2;
      const close = s.detailZoom || s.clusterMode === 'focus' || s.selectedNode?.entityType === 'collection' || graph.order < 60;
      if (!focus && !close) {
        if (shared.length) place(sharedHub, 'Shared models · ' + shared.length, true);
        if (s.showUnused && unused.size) place(unusedHub, 'Unreferenced · ' + unused.size, true);
      }
      let candidates = ids.filter(id => {
        if (priority(id) <= 1 || (focus && focus.size < 40)) return true;
        return owners.has(id) ? ratio < 0.12 || (close && unused.has(id)) : close;
      });
      // Interleave visible screen cells so a dense URL sector cannot use
      // the whole label budget before the other sectors get a caption.
      if (close && !focus) {
        const cells = new Map<number, string[]>();
        for (const id of candidates) {
          const data = sigma.getNodeDisplayData(id);
          if (!data || data.visibility === 'hidden') continue;
          const { x, y } = sigma.framedGraphToViewport(data);
          if (x < 0 || x > width || y < 55 || y > height) continue;
          const cell = Math.floor(x * 4 / width) + 4 * Math.floor(y * 4 / height);
          const bucket = cells.get(cell) ?? [];
          bucket.push(id);
          cells.set(cell, bucket);
        }
        candidates = [];
        for (let i = 0; candidates.length < ids.length; i++) {
          const before = candidates.length;
          for (const bucket of cells.values()) if (bucket[i]) candidates.push(bucket[i]);
          if (before === candidates.length) break;
        }
      }
      candidates.sort((a, b) => priority(a) - priority(b));
      for (const id of candidates) {
        const { entity_type: type, properties, label } = graph.getNodeAttributes(id);
        if (type === 'request') {
          const url = properties?.url || label;
          place(id, url.length > 28 ? '…' + url.slice(-27) : url, false, properties?.method ?? 'GET');
        } else if (type === 'collection') {
          const total = properties?.requestCount ?? graph.outDegree(id);
          const count = affected.has(id) ? affected.get(id) + '/' + total : total;
          place(id, label + ' · ' + count, true);
        } else place(id, label, false);
        if (next.length >= (ratio < 0.16 ? 40 : s.detailZoom ? 22 : 15)) break;
      }
      setLabels(next);
    };
    update();
    sigma.on('afterRender', update);
    return () => { sigma.off('afterRender', update); };
  }, [sigmaRef, clusters]);

  return labels.map(({ id, x, y, text, method, width, hub }) => (
    <span key={id} data-map-node={id} style={{
      position: 'absolute', left: x, top: y, transform: 'translate(-50%, -50%)',
      pointerEvents: 'none', zIndex: 5, maxWidth: width, overflow: 'hidden', textOverflow: 'ellipsis',
      whiteSpace: 'nowrap', fontSize: hub ? 13 : 12, fontWeight: 600, padding: '3px 7px', borderRadius: 6,
      color: theme.labelColor, background: theme.labelBackground,
      boxShadow: '0 1px 6px var(--shadow-popup)',
    }}>
      {method && <b style={{ color: theme.methods[method.toUpperCase()] }}>{method} </b>}
      {text}
    </span>
  ));
}
