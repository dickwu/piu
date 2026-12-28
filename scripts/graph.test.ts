import { getApiFocus, getApiIndex } from '../src/app/utils/graphImpact';
import { computeClusters } from '../src/app/utils/graphClustering';
import { expect, test } from 'bun:test';
import { buildGraphologyInstance, type RustGraphNode, type RustGraphEdge } from '../src/app/utils/graphDataTransform';
import { assignCommunities, blastRadius, findShortestPath, traceConnection } from '../src/app/utils/graphAlgorithms';

import { packCollections, runLayout } from '../src/app/utils/graphLayout';

function node(id: string, fx: number | null, fy: number | null): RustGraphNode {
  return { id, fx, fy, entity_type: 'model', entity_id: id, project_id: 'test', label: id,
    properties: '{}', color: '#fff', size: 2, fz: null, created_at: 0 };
}

function edge(id: string, source_id: string, target_id: string): RustGraphEdge {
  return { id, source_id, target_id, project_id: 'test', edge_type: 'model-fieldRef',
    label: '', properties: '{}', created_at: 0 };
}

test('partial caches preserve valid pairs and seed every missing or invalid pair', () => {
  const g = buildGraphologyInstance({ nodes: [node('cached', 0, -8), node('new', null, null),
    node('half', 2, null), node('invalid', NaN, Infinity)], edges: [] });
  expect(g.getNodeAttributes('cached')).toMatchObject({ x: 0, y: -8 });
  expect(g.everyNode((_, a) => Number.isFinite(a.x) && Number.isFinite(a.y))).toBe(true);
  expect(g.getAttribute('layoutCached')).toBe(false);
});

test('parallel relationships and recursive models survive import and community analysis', () => {
  const g = buildGraphologyInstance({ nodes: [node('a', 0, 0), node('b', 1, 1)],
    edges: [edge('one','a','b'), edge('two','a','b'), edge('loop','a','a'), edge('bad','a','c')] });
  assignCommunities(g);
  expect(g.size).toBe(3);
  expect(findShortestPath(g, 'a', 'b')).toEqual(['a', 'b']);
  expect(g.getAttribute('layoutCached')).toBe(true);
});


test('sibling traces cross the shared collection and blast radius follows inbound cycles', () => {
  const g = buildGraphologyInstance({
    nodes: ['hub', 'a', 'b', 'model', 'unused'].map(id => node(id, null, null)),
    edges: [edge('1','hub','a'), edge('2','hub','b'), edge('3','a','model'), edge('4','model','a')],
  });
  expect(traceConnection(g, 'a', 'b')).toEqual(['a', 'hub', 'b']);
  expect(traceConnection(g, 'hub', 'unused')).toBeNull();
  expect(blastRadius(g, 'model')).toEqual(new Set(['model', 'a', 'hub']));
  expect(packCollections(g)).toBe(false);
});

test('collection packing separates hubs, leaves and isolated models deterministically', () => {
  const nodes = ['left','right','a','b','other'].map(id => node(id, null, null));
  nodes[0].entity_type = nodes[1].entity_type = 'collection';
  nodes[2].entity_type = nodes[3].entity_type = 'request';
  const edges = [edge('1','left','a'), edge('2','right','b')];
  for (const e of edges) e.edge_type = 'col-request';
  const g = buildGraphologyInstance({ nodes, edges });
  expect(packCollections(g)).toBe(true);
  const positions = () => g.mapNodes((_, a) => [a.x, a.y].join(','));
  const first = positions();
  expect(new Set(first).size).toBe(5);
  packCollections(g);
  expect(positions()).toEqual(first);
});

test('mixed layout finishes once and cancellation prevents a stale update', () => {
  const g = buildGraphologyInstance({
    nodes: Array.from({ length: 12 }, (_, i) => node(String(i), null, null)),
    edges: Array.from({ length: 11 }, (_, i) => edge(String(i), String(i), String(i+1))),
  });
  assignCommunities(g);
  const frames = new Map<number, FrameRequestCallback>();
  let id = 0;
  const old = { requestAnimationFrame: globalThis.requestAnimationFrame, cancelAnimationFrame: globalThis.cancelAnimationFrame };
  globalThis.requestAnimationFrame = fn => { frames.set(++id, fn); return id; };
  globalThis.cancelAnimationFrame = key => { frames.delete(key); };
  try {
    let calls = 0;
    const finish = (error?: unknown) => { if (error) throw error; calls++; };
    const cancel = runLayout(g, false, finish);
    cancel();
    expect(frames.size).toBe(0);
    runLayout(g, true, finish);
    for (const [key, fn] of frames) {
      frames.delete(key);
      fn(0);
      expect(id).toBeLessThan(110);
    }
    expect(calls).toBe(1);
    expect(g.everyNode((_, a) => Number.isFinite(a.x) && Number.isFinite(a.y))).toBe(true);
  } finally {
    Object.assign(globalThis, old);
  }
});

test('isolated models share one jump target without adding any relationships', () => {
  const g = buildGraphologyInstance({
    nodes: Array.from({ length: 16 }, (_, i) => node(String(i), i, i)),
    edges: [],
  });
  assignCommunities(g);
  const clusters = computeClusters(g);
  expect(clusters.size).toBe(1);
  expect(clusters.get('cluster-0')?.name).toBe('Unlinked models');
  expect(g.size).toBe(0);
});

function apiFixture() {
  const nodes = ['Admin', 'Staff', 'create', 'read', 'body', 'result', 'base', 'field', 'unused', 'other']
    .map(id => node(id, 0, 0));
  nodes[0].entity_type = nodes[1].entity_type = 'collection';
  nodes[2].entity_type = nodes[3].entity_type = 'request';
  const edges = [
    ['Admin', 'create', 'col-request'], ['Staff', 'read', 'col-request'],
    ['create', 'body', 'req-reqModel'], ['create', 'body', 'req-resModel'],
    ['create', 'result', 'req-resModel'], ['read', 'base', 'req-resModel'],
    ['result', 'base', 'model-inherits'], ['base', 'field', 'model-fieldRef'],
    ['field', 'base', 'model-mixin'], ['unused', 'other', 'model-fieldRef'],
  ].map(([from, to, edge_type], i) => ({ ...edge(String(i), from, to), edge_type }));
  return buildGraphologyInstance({ nodes, edges });
}

test('ownership counts distinct APIs through recursive models and excludes detached chains', () => {
  const { owners, unused } = getApiIndex(apiFixture());
  expect(owners.get('body')).toEqual(new Set(['create']));
  expect(owners.get('field')).toEqual(new Set(['create', 'read']));
  expect(unused).toEqual(new Set(['unused', 'other']));
});

test('dedicated input and output flank their endpoint even with a complete old cache', () => {
  const graph = apiFixture();
  expect(packCollections(graph)).toBe(true);
  const { x, y } = graph.getNodeAttributes('create');
  for (const key of ['body', 'result']) {
    const point = graph.getNodeAttributes(key);
    expect(Math.hypot(point.x - x, point.y - y)).toBeCloseTo(13);
  }
  expect(graph.getNodeAttribute('body', 'x')).toBeLessThan(x);
  expect(graph.getNodeAttribute('result', 'x')).toBeGreaterThan(x);
  expect(computeClusters(graph).get('Admin')?.nodeIds).toEqual(new Set(['Admin', 'create', 'body', 'result']));
});

test('reverse focus includes the full impact path and both parents without sibling DTOs', () => {
  const graph = apiFixture();
  const impact = getApiFocus(graph, 'field');
  expect(impact.nodes).toEqual(new Set(['Admin', 'Staff', 'read', 'create', 'result', 'base', 'field']));
  expect(impact.edges.size).toBe(7);
  expect(getApiFocus(graph, 'create').nodes).toEqual(new Set(['Admin', 'create', 'body', 'result', 'base', 'field']));
  expect(getApiFocus(graph, 'body').edges.size).toBe(3);
});
