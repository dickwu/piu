import type Graph from 'graphology';
import forceAtlas2 from 'graphology-layout-forceatlas2';
import noverlap from 'graphology-layout-noverlap';
import { NOVERLAP_MARGIN, NOVERLAP_MAX_ITERATIONS } from './graphConstants';
import { computeClusters, spreadClusters } from './graphClustering';
import { getApiIndex } from './graphImpact';

export function packCollections(graph: Graph): boolean {
  const { parents, models, owners, unused } = getApiIndex(graph);
  const hubs = graph.filterNodes((_, a) => a.entity_type === 'collection');
  if (!hubs.length && !models.size) return false;
  const groups = hubs.map(hub => ({
    hub, members: graph.outNeighbors(hub).filter(id => models.has(id)), spacing: 36,
  }));
  const roots = [...models.keys()].filter(id => !parents.has(id));
  const shared = [...owners.keys()].filter(id => owners.get(id)!.size > 1);
  // Group shared models by the collections that use them.
  const domains = new Map(shared.map(id => [id, [...new Set([...owners.get(id)!]
    .map(r => parents.get(r) ?? ''))].sort().join('/')]));
  shared.sort();
  for (const [ids, spacing] of [[roots, 36], [shared, 22], [[...unused], 16]] as const) {
    if (ids.length) groups.push({ hub: ids[0], members: ids.slice(1), spacing });
  }
  const extent = (group: typeof groups[number]) => group.spacing * Math.sqrt(group.members.length + 3);
  groups.sort((a, b) => Number(unused.has(a.hub)) - Number(unused.has(b.hub)) || extent(b) - extent(a) || a.hub.localeCompare(b.hub));

  const placed: { x: number; y: number; radius: number }[] = [];
  for (const group of groups) {
    const { hub, members } = group;
    const radius = extent(group) + 66;
    let x = 0, y = 0, best = Infinity;
    // Try tangent circles around each placed group, preferring compact bounds.
    for (const anchor of placed) {
      // Start diagonally so the two largest groups use both viewport axes.
      const samples = placed.length === 1 ? 1 : 72;
      for (let i = 0; i < samples; i++) {
        const angle = (i + 8) * Math.PI / 36;
        const px = anchor.x + (radius + anchor.radius) * Math.cos(angle);
        const py = anchor.y + (radius + anchor.radius) * Math.sin(angle);
        const score = Math.hypot(px, py * 1.02);
        if (score >= best || placed.some(p => Math.hypot(px - p.x, py - p.y) < p.radius + radius - 0.01)) continue;
        x = px;
        y = py;
        best = score;
      }
    }
    if (placed.length && !Number.isFinite(best)) {
      x = Math.max(...placed.map(p => p.x + p.radius)) + radius;
    }
    placed.push({ x, y, radius });
    graph.mergeNodeAttributes(hub, { x, y });
    // Sort the spiral by angle so related URLs occupy adjacent sectors.
    const slots = members.map((_, i) => ({
      angle: (i * 2.399963) % (2 * Math.PI), distance: group.spacing * Math.sqrt(i + 4),
    })).sort((a, b) => a.angle - b.angle);
    const key = (id: string) => domains.get(id) ?? String(graph.getNodeAttribute(id, 'properties')?.url || id);
    members.sort((a, b) => key(a).localeCompare(key(b)) || a.localeCompare(b));
    members.forEach((id, i) => {
      const { angle, distance } = slots[i];
      graph.mergeNodeAttributes(id, {
        x: x + distance * Math.cos(angle), y: y + distance * Math.sin(angle),
      });
    });
  }
  for (const [request, dependencies] of models) {
    const satellites = [...dependencies].filter(id => owners.get(id)?.size === 1);
    const { x, y } = graph.getNodeAttributes(request);
    const input = (id: string) => graph.someOutEdge(request, id, (_, a) => a.edge_type === 'req-reqModel');
    satellites.sort((a, b) => Number(input(b)) - Number(input(a)) || a.localeCompare(b));
    satellites.forEach((id, i) => {
      // Request bodies sit left, responses right, with further references in orbit.
      const angle = satellites.length === 1 ? (input(id) ? Math.PI : 0) :
        Math.PI + i * 2 * Math.PI / satellites.length;
      graph.mergeNodeAttributes(id, { x: x + 13 * Math.cos(angle), y: y + 13 * Math.sin(angle) });
    });
  }
  return true;
}

// Work on a copy so Sigma sees one atomic update, never intermediate
// overlapping positions. Yield between bounded batches on the CPU path.
export function runLayout(graph: Graph, restart: boolean, done: (error?: unknown) => void) {
  const work = graph.copy();
  const settings = { ...forceAtlas2.inferSettings(work), barnesHutOptimize: work.order > 250 };
  let remaining = 0;
  let frame = 0;
  const step = () => {
    try {
      if (!remaining && !packCollections(work)) {
        if (!restart && work.getAttribute('layoutCached')) {
          done();
          return;
        }
        remaining = work.order > 1500 ? 48 : 100;
      }
      if (remaining > 0 && work.order > 1) {
        const iterations = Math.min(remaining, work.order > 1500 ? 2 : 10);
        forceAtlas2.assign(work, { iterations, settings });
        remaining -= iterations;
        if (remaining) {
          frame = requestAnimationFrame(step);
          return;
        }
        noverlap.assign(work, { maxIterations: NOVERLAP_MAX_ITERATIONS, settings: { margin: NOVERLAP_MARGIN } });
        spreadClusters(work, computeClusters(work));
      }
      if (work.someNode((_, a) => !Number.isFinite(a.x) || !Number.isFinite(a.y))) {
        throw new Error('Layout produced invalid coordinates');
      }
      graph.updateEachNodeAttributes((id, attrs) => {
        const { x, y } = work.getNodeAttributes(id);
        return { ...attrs, x, y };
      }, { attributes: ['x', 'y'] });
      graph.setAttribute('layoutCached', true);
    } catch (error) {
      done(error);
      return;
    }
    done();
  };
  frame = requestAnimationFrame(step);
  return () => cancelAnimationFrame(frame);
}
