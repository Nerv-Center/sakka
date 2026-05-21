import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import LocalGraphView from './LocalGraphView.vue'
import type { GraphData } from '@/composables/useLocalGraph'

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

const globalPlugins = { plugins: [i18n] }

function makeData(overrides: Partial<GraphData> = {}): GraphData {
  return {
    center: { slug: 'my-note', title: 'My Note', category_slug: 'notes', resolved: true },
    incoming: [],
    outgoing: [],
    mutual: new Set<string>(),
    ...overrides,
  }
}

// ── Basic rendering ───────────────────────────────────────────────────────────

describe('LocalGraphView — basic rendering', () => {
  it('renders an SVG element', () => {
    const w = mount(LocalGraphView, {
      props: { data: makeData() },
      global: globalPlugins,
    })
    expect(w.find('svg').exists()).toBe(true)
  })

  it('renders center node', () => {
    const w = mount(LocalGraphView, {
      props: { data: makeData() },
      global: globalPlugins,
    })
    expect(w.find('[data-testid="graph-node-center"]').exists()).toBe(true)
  })

  it('renders center circle', () => {
    const w = mount(LocalGraphView, {
      props: { data: makeData() },
      global: globalPlugins,
    })
    const circles = w.find('[data-testid="graph-node-center"]').findAll('circle')
    expect(circles.length).toBeGreaterThanOrEqual(1)
  })
})

// ── Neighbor nodes ────────────────────────────────────────────────────────────

describe('LocalGraphView — neighbor nodes', () => {
  it('renders correct number of incoming node elements', () => {
    const data = makeData({
      incoming: [
        { slug: 'note-a', title: 'Note A', category_slug: 'cat', resolved: true },
        { slug: 'note-b', title: 'Note B', category_slug: 'cat', resolved: true },
      ],
    })
    const w = mount(LocalGraphView, { props: { data }, global: globalPlugins })
    expect(w.find('[data-testid="graph-node-note-a"]').exists()).toBe(true)
    expect(w.find('[data-testid="graph-node-note-b"]').exists()).toBe(true)
  })

  it('renders correct number of outgoing node elements', () => {
    const data = makeData({
      outgoing: [
        { slug: 'fwd-a', title: 'Fwd A', category_slug: 'cat', resolved: true },
        { slug: 'fwd-b', title: 'Fwd B', category_slug: 'cat', resolved: true },
        { slug: 'fwd-c', title: 'Fwd C', category_slug: 'cat', resolved: true },
      ],
    })
    const w = mount(LocalGraphView, { props: { data }, global: globalPlugins })
    expect(w.find('[data-testid="graph-node-fwd-a"]').exists()).toBe(true)
    expect(w.find('[data-testid="graph-node-fwd-b"]').exists()).toBe(true)
    expect(w.find('[data-testid="graph-node-fwd-c"]').exists()).toBe(true)
  })

  it('total circles rendered = 1 center + neighbors', () => {
    const data = makeData({
      incoming: [
        { slug: 'in-1', title: 'In 1', category_slug: 'cat', resolved: true },
      ],
      outgoing: [
        { slug: 'out-1', title: 'Out 1', category_slug: 'cat', resolved: true },
      ],
    })
    const w = mount(LocalGraphView, { props: { data }, global: globalPlugins })
    // center + in-1 + out-1 = 3 nodes
    const circles = w.findAll('circle')
    expect(circles.length).toBe(3)
  })
})

// ── Empty state ───────────────────────────────────────────────────────────────

describe('LocalGraphView — empty state', () => {
  it('shows empty hint text when no neighbors', () => {
    const w = mount(LocalGraphView, {
      props: { data: makeData() },
      global: globalPlugins,
    })
    expect(w.find('[data-testid="graph-empty-label"]').exists()).toBe(true)
    expect(w.find('[data-testid="graph-empty-label"]').text()).toContain('no links')
  })

  it('does not show empty hint when there are incoming links', () => {
    const data = makeData({
      incoming: [{ slug: 'in-1', title: 'In 1', category_slug: 'cat', resolved: true }],
    })
    const w = mount(LocalGraphView, { props: { data }, global: globalPlugins })
    expect(w.find('[data-testid="graph-empty-label"]').exists()).toBe(false)
  })
})

// ── Navigate emit ─────────────────────────────────────────────────────────────

describe('LocalGraphView — navigate emit', () => {
  it('clicking a neighbor node emits navigate with its slug', async () => {
    const data = makeData({
      incoming: [
        { slug: 'note-a', title: 'Note A', category_slug: 'cat', resolved: true },
      ],
    })
    const w = mount(LocalGraphView, { props: { data }, global: globalPlugins })
    await w.find('[data-testid="graph-node-note-a"]').trigger('click')
    expect(w.emitted()['navigate']).toBeTruthy()
    expect(w.emitted()['navigate']![0]).toEqual(['note-a'])
  })

  it('clicking center node does NOT emit navigate', async () => {
    const w = mount(LocalGraphView, {
      props: { data: makeData() },
      global: globalPlugins,
    })
    await w.find('[data-testid="graph-node-center"]').trigger('click')
    expect(w.emitted()['navigate']).toBeFalsy()
  })

  it('clicking an outgoing node emits navigate with its slug', async () => {
    const data = makeData({
      outgoing: [
        { slug: 'fwd-x', title: 'Fwd X', category_slug: 'cat', resolved: true },
      ],
    })
    const w = mount(LocalGraphView, { props: { data }, global: globalPlugins })
    await w.find('[data-testid="graph-node-fwd-x"]').trigger('click')
    expect(w.emitted()['navigate']).toBeTruthy()
    expect(w.emitted()['navigate']![0]).toEqual(['fwd-x'])
  })
})

// ── Mutual node styling ───────────────────────────────────────────────────────

describe('LocalGraphView — mutual node', () => {
  it('applies node-mutual class to mutual nodes', () => {
    const data = makeData({
      incoming: [
        { slug: 'shared', title: 'Shared', category_slug: 'cat', resolved: true },
      ],
      outgoing: [
        { slug: 'shared', title: 'Shared', category_slug: 'cat', resolved: true },
      ],
      mutual: new Set(['shared']),
    })
    const w = mount(LocalGraphView, { props: { data }, global: globalPlugins })
    const node = w.find('[data-testid="graph-node-shared"]')
    expect(node.exists()).toBe(true)
    expect(node.classes()).toContain('node-mutual')
  })
})

// ── Broken node styling ───────────────────────────────────────────────────────

describe('LocalGraphView — broken forward link', () => {
  it('applies node-broken class to unresolved outgoing nodes', () => {
    const data = makeData({
      outgoing: [
        { slug: 'broken-link', title: 'broken-link', category_slug: '', resolved: false },
      ],
    })
    const w = mount(LocalGraphView, { props: { data }, global: globalPlugins })
    const node = w.find('[data-testid="graph-node-broken-link"]')
    expect(node.exists()).toBe(true)
    expect(node.classes()).toContain('node-broken')
  })
})
