import type Graph from 'graphology';

interface ApiIndex {
  parents: Map<string, string>;
  models: Map<string, Set<string>>;
  owners: Map<string, Set<string>>;
  unused: Set<string>;
}

// Graphs are replaced on sync. Layout and styling only mutate attributes.
const indices = new WeakMap<Graph, ApiIndex>();

export function getApiIndex(graph: Graph): ApiIndex {
  const cached = indices.get(graph);
  if (cached) return cached;
  const parents = new Map<string, string>();
  const models = new Map<string, Set<string>>();
  const owners = new Map<string, Set<string>>();
  graph.forEachNode((id, attrs) => {
    if (attrs.entity_type === 'model') owners.set(id, new Set());
    if (attrs.entity_type === 'request') models.set(id, new Set());
  });
  graph.forEachEdge((_, attrs, from, to) => {
    if (attrs.edge_type === 'col-request') parents.set(to, from);
  });
  // Each endpoint counts once, even for cycles or a DTO used in both directions.
  for (const [request, reached] of models) {
    const pending = [request];
    while (pending.length) {
      graph.forEachOutEdge(pending.pop()!, (_edge, attrs, _source, target) => {
        if (!isDependency(attrs.edge_type) || !owners.has(target) || reached.has(target)) return;
        reached.add(target);
        owners.get(target)!.add(request);
        pending.push(target);
      });
    }
  }
  const unused = new Set([...owners.keys()].filter(id => !owners.get(id)!.size));
  const index = { parents, models, owners, unused };
  indices.set(graph, index);
  return index;
}

function isDependency(type: string) {
  return type === 'req-reqModel' || type === 'req-resModel' ||
    type === 'model-inherits' || type === 'model-mixin' || type === 'model-fieldRef';
}

export function getApiFocus(graph: Graph, id: string) {
  const { owners, models, parents } = getApiIndex(graph);
  const nodes = new Set([id]);
  const edges = new Set<string>();
  if (owners.has(id)) {
    // Walk only upstream. A sibling DTO on the same endpoint is unaffected.
    const pending = [id];
    while (pending.length) {
      graph.forEachInEdge(pending.pop()!, (edge, attrs, source) => {
        if (!isDependency(attrs.edge_type)) return;
        edges.add(edge);
        if (owners.has(source) && !nodes.has(source)) pending.push(source);
        nodes.add(source);
      });
    }
  } else {
    const collection = !models.has(id);
    const requests = collection ? graph.outNeighbors(id).filter(key => models.has(key)) : [id];
    for (const request of requests) {
      nodes.add(request);
      for (const model of models.get(request)!) {
        if (!collection || owners.get(model)?.size === 1) nodes.add(model);
      }
    }
    for (const key of nodes) {
      graph.forEachOutEdge(key, (edge, attrs, _source, target) => {
        if (isDependency(attrs.edge_type) && nodes.has(target)) edges.add(edge);
      });
    }
  }
  for (const key of nodes) {
    const parent = parents.get(key);
    if (!parent) continue;
    nodes.add(parent);
    for (const edge of graph.outEdges(parent, key)) edges.add(edge);
  }
  // Give tightly mounted DTOs breathing room only in the focused projection.
  // Leave the persisted coordinates and the surrounding map unchanged.
  const positions = new Map<string, { x: number; y: number }>();
  if (nodes.size <= 12 && (models.has(id) || owners.has(id))) {
    for (const key of nodes) {
      const requests = owners.get(key);
      if (requests?.size !== 1) continue;
      const [request] = requests;
      const { x, y } = graph.getNodeAttributes(request);
      const dto = graph.getNodeAttributes(key);
      positions.set(key, { x: x + 4 * (dto.x - x), y: y + 4 * (dto.y - y) - 48 });
    }
  }
  return { nodes, edges, positions };
}
