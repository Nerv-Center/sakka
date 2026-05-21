import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '../../i18n/locales/en.json'
import EditorMetaRail from './EditorMetaRail.vue'
import OutlinePanel from './OutlinePanel.vue'
import BacklinksPanel from './BacklinksPanel.vue'
import ForwardLinksPanel from './ForwardLinksPanel.vue'
import LocalGraphView from './LocalGraphView.vue'
import type { BacklinkRef } from '@/api/types'

// ── Mock API client ──────────────────────────────────────────────────────────
vi.mock('@/api/client', () => ({
  getBacklinks: vi.fn(),
}))
import { getBacklinks } from '@/api/client'
const mockGetBacklinks = vi.mocked(getBacklinks)

// ── i18n ─────────────────────────────────────────────────────────────────────
const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})

const globalPlugins = { plugins: [i18n] }

// ── localStorage mock ────────────────────────────────────────────────────────
function createLocalStorageMock(): Storage {
  const store = new Map<string, string>()
  return {
    getItem:    (key: string) => store.get(key) ?? null,
    setItem:    (key: string, value: string) => { store.set(key, String(value)) },
    removeItem: (key: string) => { store.delete(key) },
    clear:      () => { store.clear() },
    get length() { return store.size },
    key:        (index: number) => [...store.keys()][index] ?? null,
  }
}

function makeProps(overrides: Record<string, unknown> = {}) {
  return {
    body: '= Heading\nsome text [[rust-syntax]]',
    spaceSlug: 'notes',
    postSlug: 'my-note',
    cursorLine: 0,
    ...overrides,
  }
}

const sampleBacklinks: BacklinkRef[] = [
  { slug: 'ownership', title: 'Ownership', category_slug: 'rust', context_snippet: null },
  { slug: 'lifetimes', title: 'Lifetimes', category_slug: 'rust', context_snippet: '[[my-note]] reference' },
]

// ── Tests ────────────────────────────────────────────────────────────────────

describe('EditorMetaRail — initial render', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockGetBacklinks.mockResolvedValue([])
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('renders all three section headers', async () => {
    const w = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    expect(w.find('[data-testid="meta-section-outline"]').exists()).toBe(true)
    expect(w.find('[data-testid="meta-section-backlinks"]').exists()).toBe(true)
    expect(w.find('[data-testid="meta-section-forward-links"]').exists()).toBe(true)
  })

  it('mounts OutlinePanel, BacklinksPanel, and ForwardLinksPanel', async () => {
    const w = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    expect(w.findComponent(OutlinePanel).exists()).toBe(true)
    expect(w.findComponent(BacklinksPanel).exists()).toBe(true)
    expect(w.findComponent(ForwardLinksPanel).exists()).toBe(true)
  })
})

describe('EditorMetaRail — backlinks fetching', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockGetBacklinks.mockResolvedValue([])
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('calls getBacklinks once on mount with spaceSlug + postSlug', async () => {
    mount(EditorMetaRail, {
      props: makeProps({ spaceSlug: 'notes', postSlug: 'my-note' }),
      global: globalPlugins,
    })
    await flushPromises()
    expect(mockGetBacklinks).toHaveBeenCalledTimes(1)
    expect(mockGetBacklinks).toHaveBeenCalledWith('notes', 'my-note')
  })

  it('refetches backlinks when postSlug changes', async () => {
    const w = mount(EditorMetaRail, {
      props: makeProps({ spaceSlug: 'notes', postSlug: 'note-a' }),
      global: globalPlugins,
    })
    await flushPromises()
    expect(mockGetBacklinks).toHaveBeenCalledTimes(1)

    await w.setProps({ postSlug: 'note-b' })
    await flushPromises()
    expect(mockGetBacklinks).toHaveBeenCalledTimes(2)
    expect(mockGetBacklinks).toHaveBeenLastCalledWith('notes', 'note-b')
  })

  it('passes loaded backlinks to BacklinksPanel', async () => {
    mockGetBacklinks.mockResolvedValue(sampleBacklinks)
    const w = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    const panel = w.findComponent(BacklinksPanel)
    expect(panel.props('backlinks')).toHaveLength(2)
  })

  it('passes error to BacklinksPanel when fetch fails', async () => {
    mockGetBacklinks.mockRejectedValue(new Error('Network error'))
    const w = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    const panel = w.findComponent(BacklinksPanel)
    expect(panel.props('error')).toBeTruthy()
    expect(panel.props('loading')).toBe(false)
  })
})

describe('EditorMetaRail — section collapse persistence', () => {
  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('persists section collapse state across re-mounts', async () => {
    const ls = createLocalStorageMock()
    vi.stubGlobal('localStorage', ls)
    mockGetBacklinks.mockResolvedValue([])

    // Mount once and collapse the backlinks section
    const w1 = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    const hdr = w1.find('[data-testid="meta-section-backlinks"] .section-hdr')
    await hdr.trigger('click')
    // Body should be hidden
    expect(w1.find('[data-testid="meta-backlinks-body"]').exists()).toBe(false)

    // Unmount + re-mount — localStorage retains the collapsed state
    w1.unmount()
    const w2 = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    expect(w2.find('[data-testid="meta-backlinks-body"]').exists()).toBe(false)
  })

  it('defaults all sections to open when localStorage is empty', async () => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockGetBacklinks.mockResolvedValue([])
    const w = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    expect(w.find('[data-testid="meta-outline-body"]').exists()).toBe(true)
    expect(w.find('[data-testid="meta-backlinks-body"]').exists()).toBe(true)
    expect(w.find('[data-testid="meta-forward-links-body"]').exists()).toBe(true)
  })
})

describe('EditorMetaRail — navigate emit forwarding', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockGetBacklinks.mockResolvedValue(sampleBacklinks)
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('bubbles navigate from BacklinksPanel up through EditorMetaRail', async () => {
    const w = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    const panel = w.findComponent(BacklinksPanel)
    await panel.vm.$emit('navigate', 'ownership', 'rust')
    const emitted = w.emitted()['navigate']
    expect(emitted).toBeTruthy()
    expect(emitted![0]).toEqual(['ownership', 'rust'])
  })
})

// ── Graph section tests ───────────────────────────────────────────────────────

describe('EditorMetaRail — graph section', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockGetBacklinks.mockResolvedValue([])
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('renders graph section header', async () => {
    const w = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    expect(w.find('[data-testid="meta-section-graph"]').exists()).toBe(true)
  })

  it('graph section is collapsed by default (LocalGraphView not mounted)', async () => {
    const w = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    expect(w.find('[data-testid="meta-graph-body"]').exists()).toBe(false)
    expect(w.findComponent(LocalGraphView).exists()).toBe(false)
  })

  it('clicking graph section header expands it and mounts LocalGraphView', async () => {
    const w = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    const hdr = w.find('[data-testid="meta-section-graph"] .section-hdr')
    await hdr.trigger('click')
    expect(w.find('[data-testid="meta-graph-body"]').exists()).toBe(true)
    expect(w.findComponent(LocalGraphView).exists()).toBe(true)
  })

  it('persists graph section open state across re-mounts', async () => {
    const ls = createLocalStorageMock()
    vi.stubGlobal('localStorage', ls)

    // Mount and open the graph section
    const w1 = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    const hdr = w1.find('[data-testid="meta-section-graph"] .section-hdr')
    await hdr.trigger('click')
    expect(w1.find('[data-testid="meta-graph-body"]').exists()).toBe(true)

    w1.unmount()
    const w2 = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()
    expect(w2.find('[data-testid="meta-graph-body"]').exists()).toBe(true)
  })

  it('navigate from LocalGraphView bubbles up through EditorMetaRail', async () => {
    const w = mount(EditorMetaRail, { props: makeProps(), global: globalPlugins })
    await flushPromises()

    // Open the graph section
    const hdr = w.find('[data-testid="meta-section-graph"] .section-hdr')
    await hdr.trigger('click')

    const graphView = w.findComponent(LocalGraphView)
    expect(graphView.exists()).toBe(true)
    await graphView.vm.$emit('navigate', 'some-note')
    const emitted = w.emitted()['navigate']
    expect(emitted).toBeTruthy()
    expect(emitted![0]).toEqual(['some-note'])
  })
})
