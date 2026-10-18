import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { createI18n } from 'vue-i18n'
import { mount, config, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import en from '@/i18n/locales/en.json'
import SectionsEditor from './SectionsEditor.vue'
import FieldRenderer from '@/components/FieldRenderer.vue'
import * as clientModule from '@/api/client'

// Preview storage belongs to the backend. Keep every mounted editor isolated,
// including tests concerned only with fields or read-only interaction.
beforeEach(() => {
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ token: 'test-token' }), {
    status: 200, headers: { 'Content-Type': 'application/json' },
  })))
})
enableAutoUnmount(cleanup => afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.unstubAllGlobals()
}))

// vi.mock is hoisted: it intercepts the module before SectionsEditor imports it.
// heroPreview is stubbed so it never hits the network; renderHomePreview is a
// passthrough that calls global fetch — tests stub fetch themselves as needed.
vi.mock('@/api/client', () => ({
  heroPreview: vi.fn(async () => ''),
  renderHomePreview: vi.fn(async (body: unknown) => {
    const res = await fetch('/home-sections/render', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    })
    return res.json()
  }),
}))

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

const SPACE_TYPES = [
  { name: 'posts', label: 'Posts', fields: [{ name: 'section_style', label: 'Style', field_type: 'section_style' }] },
  { name: 'hero', label: 'Hero', fields: [{ name: 'source', label: 'Content', field_type: 'select', options: ['recent', 'picked'] }] },
]

function mountEditor(extra = {}) {
  return mount(SectionsEditor, {
    props: {
      scope: { slug: 'x', name: 'X', space_type: 'blog' } as never,
      modelValue: [{ type: 'posts', section_style: 'grid' }],
      sectionTypes: SPACE_TYPES, theme: 'vanilla-base', brand: 'X', ...extra,
    },
    global: { stubs: { teleport: true } },
  })
}

const GROUPED_TYPES = [
  {
    name: 'hero', label: 'Hero',
    fields: [
      { name: 'source', label: 'What the hero features', field_type: 'select', options: ['spaces', 'recent'], group: 'Content' },
      { name: 'top_bar', label: 'Site nav rides inside the band', field_type: 'boolean', group: 'Band',
        hint: 'The nav rides inside the hero.' },
      { name: 'sticky', label: 'Pin while scrolling', field_type: 'boolean', group: 'Band' },
      { name: 'sticky_height', label: 'Scroll distance', field_type: 'text', group: 'Band',
        show_when: { field: 'sticky', eq: true } },
      { name: 'hero_image', label: 'Image', field_type: 'image', group: 'Mascot', collapsible: true },
      { name: 'mascot_size', label: 'Size', field_type: 'select', options: ['sm', 'lg'], default: 'lg', group: 'Mascot',
        collapsible: true, control: 'segmented' },
    ],
  },
]

describe('SectionsEditor field groups', () => {
  function mountGrouped(section: Record<string, unknown>) {
    return mount(SectionsEditor, {
      props: {
        scope: { slug: 'x', name: 'X', space_type: 'blog' } as never,
        modelValue: [section as never],
        sectionTypes: GROUPED_TYPES as never, theme: 'vanilla-base', brand: 'X',
      },
      global: { stubs: { teleport: true } },
    })
  }

  it('renders schema groups as titled sections and keeps ungrouped fields flat', () => {
    const w = mountGrouped({ type: 'hero' })
    const groups = w.findAll('.field-group')
    expect(groups.map(g => g.attributes('data-group'))).toEqual(['Content', 'Band', 'Mascot'])
    expect(w.text()).toContain('The nav rides inside the hero.')
    w.unmount()
  })

  it('show_when hides a field until its condition holds', async () => {
    const w = mountGrouped({ type: 'hero' })
    expect(w.text()).not.toContain('Scroll distance')
    await w.setProps({ modelValue: [{ type: 'hero', sticky: true } as never] })
    expect(w.text()).toContain('Scroll distance')
    w.unmount()
  })

  it('a collapsible group starts closed when empty and open when a field is set', () => {
    const empty = mountGrouped({ type: 'hero' })
    const mascotClosed = empty.findAll('.field-group').at(2)!
    expect(mascotClosed.text()).not.toContain('Size')

    // Adding a section seeds schema defaults - those must NOT count as "set".
    const seeded = mountGrouped({ type: 'hero', mascot_size: 'lg' })
    const mascotSeeded = seeded.findAll('.field-group').at(2)!
    expect(mascotSeeded.text()).not.toContain('Image')

    const filled = mountGrouped({ type: 'hero', hero_image: 'media/mascot.png' })
    const mascotOpen = filled.findAll('.field-group').at(2)!
    expect(mascotOpen.text()).toContain('Size')
    empty.unmount()
    seeded.unmount()
    filled.unmount()
  })

  it('a segmented field renders as a segmented control inside its group', () => {
    const w = mountGrouped({ type: 'hero', hero_image: 'media/mascot.png' })
    const mascot = w.findAll('.field-group').at(2)!
    expect(mascot.find('.seg').exists()).toBe(true)
    w.unmount()
  })
})

describe('SectionsEditor', () => {
  it('opens the available section types from the Add section toolbar', async () => {
    const w = mountEditor()
    expect(w.findAll('[data-testid="portal-section-row"]')).toHaveLength(1)
    expect(w.find('[data-testid="portal-add-hero"]').exists()).toBe(false)
    await w.get('[data-testid="portal-add-section"]').trigger('click')
    expect(w.find('[data-testid="portal-add-hero"]').exists()).toBe(true)
    expect(w.find('[data-testid="portal-add-posts"]').exists()).toBe(true)
  })
  it('choosing a type appends a section and closes the picker', async () => {
    const w = mountEditor()
    await w.get('[data-testid="portal-add-section"]').trigger('click')
    await w.find('[data-testid="portal-add-hero"]').trigger('click')
    expect(w.find('[role="dialog"]').exists()).toBe(false)
    const emitted = w.emitted('update:modelValue')
    expect(emitted).toBeTruthy()
    const last = emitted!.at(-1)![0] as unknown[]
    expect(last).toHaveLength(2)
    expect((last[1] as { type: string }).type).toBe('hero')
  })
  it('remove drops a section and emits', async () => {
    const w = mountEditor()
    await w.find('[title="Remove"]').trigger('click')
    expect((w.emitted('update:modelValue')!.at(-1)![0] as unknown[])).toHaveLength(0)
  })

  it('coerces number field: string "7" → Number(7), empty string → key deleted', async () => {
    const numberField = { name: 'count', label: 'Count', field_type: 'number' }
    const w = mountEditor({
      modelValue: [{ type: 'posts' }],
      sectionTypes: [
        { name: 'posts', label: 'Posts', fields: [numberField] },
      ],
    })
    const fr = w.findComponent(FieldRenderer)
    // Emit raw string '7' — SectionsEditor must coerce to Number 7.
    await fr.vm.$emit('update', '7')
    let emitted = w.emitted('update:modelValue')!
    let sections = emitted.at(-1)![0] as Record<string, unknown>[]
    expect(sections[0]!['count']).toBe(7)
    expect(typeof sections[0]!['count']).toBe('number')
    // Emit empty string — key should be deleted (absent = engine default).
    await fr.vm.$emit('update', '')
    emitted = w.emitted('update:modelValue')!
    sections = emitted.at(-1)![0] as Record<string, unknown>[]
    expect(Object.prototype.hasOwnProperty.call(sections[0], 'count')).toBe(false)
  })

  it('renders a preset (layout) field full-width like the other style pickers', () => {
    // The layout picker is field_type 'preset'; it must get the full-width
    // `field-style` treatment (own row, multi-column grid) like section_style/
    // card_style/hero_*, not the narrow inline `.field` that collapses it to a
    // single column.
    const w = mountEditor({
      scope: null,
      modelValue: [{ type: 'spaces', layout: 'cards' }],
      sectionTypes: [
        { name: 'spaces', label: 'Spaces', fields: [{ name: 'layout', label: 'Layout', field_type: 'preset' }] },
      ],
    })
    expect(w.findAll('.field-style')).toHaveLength(1)
  })

  it('coerces slugs field: newline-separated string → array of strings', async () => {
    const slugsField = { name: 'slugs', label: 'Slugs', field_type: 'slugs' }
    const w = mountEditor({
      modelValue: [{ type: 'hero' }],
      sectionTypes: [
        { name: 'hero', label: 'Hero', fields: [slugsField] },
      ],
    })
    const fr = w.findComponent(FieldRenderer)
    await fr.vm.$emit('update', 'a\nb')
    const emitted = w.emitted('update:modelValue')!
    const sections = emitted.at(-1)![0] as Record<string, unknown>[]
    expect(sections[0]!['slugs']).toEqual(['a', 'b'])
  })

  describe('hero section uses real-partial fragment, not client mirror', () => {
    let capturedHtml: string
    let fetchSpy: ReturnType<typeof vi.fn>

    beforeEach(() => {
      capturedHtml = ''

      // Earlier field tests also mount hero sections.
      vi.mocked(clientModule.heroPreview).mockClear()

      // Wire heroPreview mock to return a recognisable fragment.
      vi.mocked(clientModule.heroPreview).mockImplementation(async () =>
        '<div class="hero-stage">FRAGMENT</div>',
      )

      // Stub global fetch so usePreviewFrame.render (POST /api/preview/html) doesn't
      // actually hit the network; capture the posted HTML so we can assert the fragment.
      fetchSpy = vi.fn(async (url: string, init?: RequestInit) => {
        if (typeof url === 'string' && url.includes('/api/preview/html')) {
          if (init?.body) {
            try { capturedHtml = JSON.parse(init.body as string).html ?? '' } catch { /* ignore */ }
          }
          return new Response(JSON.stringify({ token: 'test-token' }), {
            status: 200,
            headers: { 'Content-Type': 'application/json' },
          })
        }
        return new Response('{}', { status: 200 })
      })
      vi.stubGlobal('fetch', fetchSpy)
    })

    afterEach(() => {
      vi.mocked(clientModule.heroPreview).mockReset()
    })

    it('hero section is previewed via the real-partial fragment, not a client mirror', async () => {
      const heroSection = {
        type: 'hero',
        hero_style: 'focus',
        decorator: 'rune',
        source: 'recent',
        top_bar: false,
        sidebar_bg: '',
        hero_image: '',
      }

      const w = mount(SectionsEditor, {
        props: {
          scope: { slug: 'x', name: 'X', space_type: 'blog' } as never,
          modelValue: [heroSection],
          sectionTypes: [
            { name: 'hero', label: 'Hero', fields: [
              { name: 'hero_style', label: 'Style', field_type: 'hero_style' },
              { name: 'source', label: 'Content', field_type: 'select', options: ['recent', 'picked'] },
            ]},
          ],
          theme: 'vanilla-base',
          brand: 'TestBrand',
        },
        global: { stubs: { teleport: true } },
      })

      // Wait for onMounted (setTimeout 0) + ensureHeroFragments + frame.render
      await flushPromises()
      await new Promise(r => setTimeout(r, 50))
      await flushPromises()

      // heroPreview must have been called with THIS hero section's REAL props
      // (theme + style/decorator/source/top_bar) — the faithful preview depends on
      // the section's actual knobs reaching the server renderer, not defaults.
      // Match the relevant render even if this editor re-renders.
      expect(vi.mocked(clientModule.heroPreview).mock.calls).toContainEqual([
        'vanilla-base',
        expect.objectContaining({
          hero_style: 'focus', decorator: 'rune', source: 'recent', top_bar: false,
        }),
        expect.any(AbortSignal),
      ])

      // The fragment HTML must appear in the preview body posted to /api/preview/html
      expect(capturedHtml).toContain('hero-stage')
      expect(capturedHtml).toContain('FRAGMENT')

      w.unmount()
    })
  })
})

describe('SectionsEditor preview reactivity', () => {
  let bodies: string[]

  beforeEach(() => {
    bodies = []
    const fetchSpy = vi.fn(async (url: string, init?: RequestInit) => {
      if (typeof url === 'string' && url.includes('/api/preview/html')) {
        if (init?.body) {
          try { bodies.push(JSON.parse(init.body as string).html ?? '') } catch { /* ignore */ }
        }
        return new Response(JSON.stringify({ token: 't' }), {
          status: 200, headers: { 'Content-Type': 'application/json' },
        })
      }
      return new Response('{}', { status: 200 })
    })
    vi.stubGlobal('fetch', fetchSpy)
  })

  // onMounted render (setTimeout 0) + the watch debounce (200ms) + a margin.
  async function settle() {
    await flushPromises()
    await new Promise(r => setTimeout(r, 250))
    await flushPromises()
  }

  it('re-renders the preview when previewHeader changes, not only when sections change', async () => {
    const w = mountEditor({ previewHeader: '<header>OLD-HEADER</header>' })
    await settle()
    const countAfterMount = bodies.length
    expect(countAfterMount).toBeGreaterThan(0)
    expect(bodies.at(-1)).toContain('OLD-HEADER')

    await w.setProps({ previewHeader: '<header>NEW-HEADER</header>' })
    await settle()

    expect(bodies.length).toBeGreaterThan(countAfterMount)   // a fresh render fired
    expect(bodies.at(-1)).toContain('NEW-HEADER')
    w.unmount()
  })

  it('seeds the preview document with the admin mode so the preview follows light/dark', async () => {
    const w = mountEditor({ mode: 'dark' })
    await settle()
    expect(bodies.at(-1)).toMatch(/var m\s*=\s*"dark"/)
    w.unmount()
  })
})

describe('SectionsEditor home server-render path', () => {
  it('home path POSTs the unsaved config to /home-sections/render and shows the returned token', async () => {
    const calls: unknown[] = []
    vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
      if (typeof url === 'string' && url.includes('/home-sections/render')) {
        calls.push(JSON.parse(init!.body as string))
        return new Response(JSON.stringify({ token: 'TK' }), { status: 200, headers: { 'Content-Type': 'application/json' } })
      }
      return new Response('{}', { status: 200 })
    }))
    const w = mount(SectionsEditor, { props: {
      scope: null, modelValue: [{ type: 'spaces', card_style: 'minimal' }],
      sectionTypes: [{ name: 'spaces', label: 'Spaces', fields: [{ name: 'card_style', label: 'Card', field_type: 'card_style' }] }],
      theme: 'vanilla-base', brand: 'Home', mode: 'dark',
      homeChrome: { nav_links: [], header: {}, footer: { text: '' } },
    }, global: { stubs: { teleport: true } } })
    await flushPromises(); await new Promise(r => setTimeout(r, 250)); await flushPromises()
    expect(calls.length).toBeGreaterThan(0)
    expect((calls.at(-1) as Record<string, unknown>).sections).toBeDefined()
    const sections = (calls.at(-1) as { sections: { card_style?: string }[] }).sections
    expect(sections[0]?.card_style).toBe('minimal')
    expect((calls.at(-1) as { mode: string }).mode).toBe('dark')
    w.unmount()
  })
})

describe('SectionsEditor posts-body scope guard', () => {
  // Both catalogs are named "posts" but are unrelated shapes from separate
  // registries — home_sections.rs::section_type_defs vs.
  // spaces.rs::section_types. isHomePostsSection() (SectionsEditor.vue) is
  // what keeps them from crossing streams; these tests pin BOTH directions
  // of that guard directly, at the level where it lives — PostsSectionBody's
  // own tests mount it standalone and can't reach a routing decision made
  // one component up.
  const HOME_POSTS_TYPE = {
    name: 'posts', label: 'Posts',
    fields: [
      { name: 'source', label: 'Source', field_type: 'select', default: 'recent', options: ['recent', 'featured'] },
      { name: 'layout', label: 'Layout', field_type: 'preset', default: 'cards', options: [] },
      { name: 'title', label: 'Section title', field_type: 'text' },
      { name: 'count', label: 'Number of posts', field_type: 'number', default: 6 },
      { name: 'space', label: 'Filter by space (slug)', field_type: 'text' },
      { name: 'slugs', label: 'Post slugs (space/category/post)', field_type: 'slugs', default: [] },
    ],
  }
  const SPACE_POSTS_TYPE = {
    name: 'posts', label: 'Posts',
    fields: [
      { name: 'section_style', label: 'Style', field_type: 'section_style', default: 'grid' },
      { name: 'limit', label: 'Posts to show', field_type: 'number' },
    ],
  }

  it('scope===null (home) mounts the bespoke PostsSectionBody, not the generic field renderer', () => {
    const w = mount(SectionsEditor, {
      props: {
        scope: null,
        modelValue: [{ type: 'posts', source: 'recent', count: 6 }],
        sectionTypes: [HOME_POSTS_TYPE],
        theme: 'vanilla-base', brand: 'Home',
      },
      global: { stubs: { teleport: true } },
    })
    expect(w.find('[data-testid="posts-section-body"]').exists()).toBe(true)
    // PostsSectionBody itself reuses SectionFieldRow (-> FieldRenderer) for
    // exactly one field (Layout) — see PostsSectionBody.vue. Exactly 1 here
    // confirms only that reuse ran; the generic per-type-field loop (which
    // would add a FieldRenderer for each of source/title/count/space/slugs
    // too, 6 total) never fired for this row.
    expect(w.findAllComponents(FieldRenderer)).toHaveLength(1)
    expect(w.text()).not.toContain('Number of posts') // count's generic-renderer label
    w.unmount()
  })

  it('a space-scoped "posts" row (different shape, same name) renders generically — bespoke body never mounts', () => {
    const w = mount(SectionsEditor, {
      props: {
        scope: { slug: 'x', name: 'X', space_type: 'blog' } as never,
        modelValue: [{ type: 'posts', section_style: 'grid' }],
        sectionTypes: [SPACE_POSTS_TYPE],
        theme: 'vanilla-base', brand: 'X',
      },
      global: { stubs: { teleport: true } },
    })
    expect(w.find('[data-testid="posts-section-body"]').exists()).toBe(false)
    expect(w.findComponent(FieldRenderer).exists()).toBe(true)
    w.unmount()
  })
})


it('read-only section editors retain the preview and disclosure access without emitting edits', async () => {
  vi.useFakeTimers()
  const wrapper = mountEditor({ readonly: true })
  // Exercise the initial preview rather than racing its zero-delay timer.
  await vi.advanceTimersByTimeAsync(0)
  const previewFetch = vi.mocked(fetch)
  expect(previewFetch).toHaveBeenCalledWith('/api/preview/html', expect.objectContaining({
    method: 'POST', body: expect.stringContaining('grid'), signal: expect.any(AbortSignal),
  }))
  const signal = (previewFetch.mock.calls[0]![1] as RequestInit).signal!
  expect(signal.aborted).toBe(false)
  expect(wrapper.findAll('iframe')).toHaveLength(2)
  expect(wrapper.get('[data-testid="portal-add-section"]').attributes('disabled')).toBeDefined()
  await wrapper.get('[data-testid="portal-add-section"]').trigger('click')
  const field = wrapper.findComponent(FieldRenderer)
  if (field.exists()) field.vm.$emit('update', 'list')
  await vi.advanceTimersByTimeAsync(0)
  expect(wrapper.emitted('update:modelValue')).toBeUndefined()
  wrapper.unmount()
  expect(signal.aborted).toBe(true)
})
