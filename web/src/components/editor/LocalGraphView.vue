<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { GraphData, GraphNode } from '@/composables/useLocalGraph'

const props = withDefaults(defineProps<{
  data: GraphData
  width?: number
  height?: number
}>(), {
  width: 220,
  height: 200,
})

const emit = defineEmits<{
  'navigate': [slug: string]
}>()

const { t } = useI18n()

// ── Layout constants ──────────────────────────────────────────────────────────

const NODE_R   = 7   // center node radius
const LEAF_R   = 5   // neighbor node radius
const RADIUS   = 78  // orbit radius
const LABEL_DY = 14  // vertical distance from node center to label baseline

// ── Radial layout ─────────────────────────────────────────────────────────────

const cx = computed(() => props.width  / 2)
const cy = computed(() => props.height / 2)

/**
 * Distribute n items evenly across an angular arc [startAngle, endAngle].
 * Returns an array of (x, y) points.
 */
function radialPoints(
  n: number,
  startAngle: number,
  endAngle: number,
  r: number,
  originX: number,
  originY: number,
): Array<{ x: number; y: number }> {
  if (n === 0) return []
  const step = n === 1 ? 0 : (endAngle - startAngle) / (n - 1)
  return Array.from({ length: n }, (_, i) => {
    const a = startAngle + i * step
    return {
      x: originX + r * Math.cos(a),
      y: originY + r * Math.sin(a),
    }
  })
}

interface PositionedNode extends GraphNode {
  x: number
  y: number
  isMutual: boolean
  isCenter: boolean
}

const positioned = computed<PositionedNode[]>(() => {
  const { center, incoming, outgoing, mutual } = props.data
  const nodes: PositionedNode[] = []

  // Center
  nodes.push({ ...center, x: cx.value, y: cy.value, isMutual: false, isCenter: true })

  // Mutual nodes at the top (12 o'clock, evenly spaced near top)
  const mutualNodes = incoming.filter(n => mutual.has(n.slug))
  // Distribute mutuals at top: angles around -π/2 (straight up), spread ±15° each
  const mutualSpread = Math.PI / 12  // 15 degrees
  const mutualPoints = radialPoints(
    mutualNodes.length,
    -Math.PI / 2 - mutualNodes.length / 2 * mutualSpread,
    -Math.PI / 2 + mutualNodes.length / 2 * mutualSpread,
    RADIUS,
    cx.value,
    cy.value,
  )
  mutualNodes.forEach((n, i) => {
    nodes.push({ ...n, x: mutualPoints[i]!.x, y: mutualPoints[i]!.y, isMutual: true, isCenter: false })
  })

  // Incoming-only: left half (π/2 → 3π/2, i.e. 90° → 270°, going through 180°)
  const incomingOnly = incoming.filter(n => !mutual.has(n.slug))
  const inPoints = radialPoints(
    incomingOnly.length,
    Math.PI / 2,     // 90° (bottom-left start)
    3 * Math.PI / 2, // 270° (top-left end)
    RADIUS,
    cx.value,
    cy.value,
  )
  incomingOnly.forEach((n, i) => {
    nodes.push({ ...n, x: inPoints[i]!.x, y: inPoints[i]!.y, isMutual: false, isCenter: false })
  })

  // Outgoing-only: right half (-π/2 → π/2, i.e. 270° → 90°, going through 0°)
  const outgoingOnly = outgoing.filter(n => !mutual.has(n.slug))
  const outPoints = radialPoints(
    outgoingOnly.length,
    -Math.PI / 2,    // -90° / 270° (top-right start)
    Math.PI / 2,     //  90° (bottom-right end)
    RADIUS,
    cx.value,
    cy.value,
  )
  outgoingOnly.forEach((n, i) => {
    nodes.push({ ...n, x: outPoints[i]!.x, y: outPoints[i]!.y, isMutual: false, isCenter: false })
  })

  return nodes
})

// Map slug → position for edge drawing
const posMap = computed<Map<string, PositionedNode>>(() => {
  const m = new Map<string, PositionedNode>()
  for (const n of positioned.value) m.set(n.slug, n)
  return m
})

const isEmpty = computed(() =>
  props.data.incoming.length === 0 && props.data.outgoing.length === 0,
)

// ── Edge helpers ──────────────────────────────────────────────────────────────

interface Edge {
  x1: number; y1: number; x2: number; y2: number
  isIncoming: boolean
  isMutual: boolean
  isBroken: boolean
}

const edges = computed<Edge[]>(() => {
  const center = posMap.value.get(props.data.center.slug)
  if (!center) return []
  const result: Edge[] = []

  for (const n of props.data.incoming) {
    const pos = posMap.value.get(n.slug)
    if (!pos) continue
    result.push({
      x1: pos.x, y1: pos.y,
      x2: center.x, y2: center.y,
      isIncoming: true,
      isMutual: props.data.mutual.has(n.slug),
      isBroken: false,
    })
  }

  for (const n of props.data.outgoing) {
    if (props.data.mutual.has(n.slug)) continue  // already drawn as incoming
    const pos = posMap.value.get(n.slug)
    if (!pos) continue
    result.push({
      x1: center.x, y1: center.y,
      x2: pos.x, y2: pos.y,
      isIncoming: false,
      isMutual: false,
      isBroken: !n.resolved,
    })
  }

  return result
})

// ── Arrowhead marker IDs ──────────────────────────────────────────────────────

const MARKER_IN      = 'lgv-arrow-in'
const MARKER_OUT     = 'lgv-arrow-out'
const MARKER_BROKEN  = 'lgv-arrow-broken'

// ── Label truncation ──────────────────────────────────────────────────────────

function truncate(s: string, max = 14): string {
  return s.length <= max ? s : s.slice(0, max - 1) + '…'
}

// ── Interaction ───────────────────────────────────────────────────────────────

function handleNodeClick(node: PositionedNode) {
  if (node.isCenter) return
  emit('navigate', node.slug)
}
</script>

<template>
  <div class="local-graph" :class="{ 'local-graph-empty': isEmpty }" data-testid="local-graph">
    <svg
      :width="width"
      :height="height"
      :viewBox="`0 0 ${width} ${height}`"
      aria-label="Local graph"
    >
      <!-- Arrow markers -->
      <defs>
        <marker
          :id="MARKER_IN"
          markerWidth="6" markerHeight="6"
          refX="5" refY="3"
          orient="auto"
        >
          <path d="M0,0 L0,6 L6,3 z" class="arrow-in" />
        </marker>
        <marker
          :id="MARKER_OUT"
          markerWidth="6" markerHeight="6"
          refX="5" refY="3"
          orient="auto"
        >
          <path d="M0,0 L0,6 L6,3 z" class="arrow-out" />
        </marker>
        <marker
          :id="MARKER_BROKEN"
          markerWidth="6" markerHeight="6"
          refX="5" refY="3"
          orient="auto"
        >
          <path d="M0,0 L0,6 L6,3 z" class="arrow-broken" />
        </marker>
      </defs>

      <!-- Edges -->
      <line
        v-for="(e, i) in edges"
        :key="i"
        :x1="e.x1" :y1="e.y1"
        :x2="e.x2" :y2="e.y2"
        class="edge"
        :class="{
          'edge-incoming': e.isIncoming,
          'edge-outgoing': !e.isIncoming && !e.isBroken,
          'edge-mutual': e.isMutual,
          'edge-broken': e.isBroken,
        }"
        :marker-end="e.isBroken
          ? `url(#${MARKER_BROKEN})`
          : e.isIncoming
            ? `url(#${MARKER_IN})`
            : `url(#${MARKER_OUT})`"
      />

      <!-- Nodes -->
      <g
        v-for="node in positioned"
        :key="node.slug"
        :data-testid="node.isCenter ? 'graph-node-center' : `graph-node-${node.slug}`"
        :class="[
          'graph-node',
          node.isCenter ? 'node-center' : 'node-leaf',
          node.isMutual ? 'node-mutual' : '',
          !node.resolved && !node.isCenter ? 'node-broken' : '',
        ]"
        @click="handleNodeClick(node)"
      >
        <circle
          :cx="node.x"
          :cy="node.y"
          :r="node.isCenter ? NODE_R : LEAF_R"
        />
        <text
          :x="node.x"
          :y="node.y + (node.isCenter ? NODE_R : LEAF_R) + LABEL_DY"
          text-anchor="middle"
          class="node-label"
        >{{ truncate(node.title) }}</text>
        <!-- Browser-native tooltip via SVG <title> -->
        <title>{{ node.isCenter ? t('editor.metaRail.graph.youAreHere') : node.title }}</title>
      </g>

      <!-- Empty state text (rendered inside SVG for alignment) -->
      <text
        v-if="isEmpty"
        :x="cx"
        :y="cy + NODE_R + 24"
        text-anchor="middle"
        class="empty-label"
        data-testid="graph-empty-label"
      >{{ t('editor.metaRail.graph.empty') }}</text>
    </svg>
  </div>
</template>

<style scoped>
.local-graph {
  display: flex;
  justify-content: center;
  padding: 6px 0 4px;
  overflow: hidden;
}

/* ── Edges ───────────────────────────────────────────────────────────── */
.edge {
  stroke-width: 1;
  fill: none;
}
.edge-incoming {
  stroke: var(--admin-accent, #4f83cc);
  opacity: 0.5;
}
.edge-outgoing {
  stroke: var(--admin-border, #d1d5db);
}
.edge-mutual {
  stroke: var(--admin-accent, #4f83cc);
  opacity: 0.7;
}
.edge-broken {
  stroke: #be4b4b;
  stroke-dasharray: 4 3;
  opacity: 0.7;
}

/* ── Arrow markers ────────────────────────────────────────────────────── */
.arrow-in {
  fill: var(--admin-accent, #4f83cc);
  opacity: 0.6;
}
.arrow-out {
  fill: var(--admin-border, #d1d5db);
}
.arrow-broken {
  fill: #be4b4b;
  opacity: 0.7;
}

/* ── Nodes ────────────────────────────────────────────────────────────── */
.node-center circle {
  fill: var(--admin-accent, #4f83cc);
}
.node-center {
  cursor: default;
}

.node-leaf circle {
  fill: var(--admin-accent-soft, rgba(79,131,204,0.18));
  stroke: var(--admin-accent, #4f83cc);
  stroke-width: 1;
}
.node-leaf {
  cursor: pointer;
}
.node-leaf:hover circle {
  fill: var(--admin-accent, #4f83cc);
  opacity: 0.8;
}

.node-mutual circle {
  fill: var(--admin-accent-soft, rgba(79,131,204,0.18));
  stroke: var(--admin-accent, #4f83cc);
  stroke-width: 2;
}

.node-broken circle {
  fill: transparent;
  stroke: #be4b4b;
  stroke-dasharray: 3 2;
  stroke-width: 1.5;
}
.node-broken:hover circle {
  fill: #fef2f2;
}

/* ── Labels ──────────────────────────────────────────────────────────── */
.node-label {
  font-size: 10px;
  fill: var(--admin-fg, #111827);
  font-family: 'Inter', system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif;
  pointer-events: none;
  user-select: none;
}
.node-center .node-label {
  font-weight: 600;
}

.empty-label {
  font-size: 11px;
  fill: var(--admin-muted, #9ca3af);
  font-family: 'Inter', system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif;
  pointer-events: none;
}
</style>
