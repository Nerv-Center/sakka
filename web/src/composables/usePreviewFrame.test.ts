import { describe, it, expect, vi, beforeEach } from 'vitest'
import { ref, effectScope } from 'vue'
import { buildPreviewDoc, usePreviewFrame } from './usePreviewFrame'

describe('buildPreviewDoc', () => {
  it('initializes a preview even when opaque-origin storage is denied', () => {
    const html = buildPreviewDoc({ theme: 't', body: '' })
    const script = html.match(/<script>(.*?)<\/script>/s)![1]!
    expect(() => new Function('document', 'localStorage', script)(document, {
      getItem() { throw new DOMException('Opaque origin', 'SecurityError') },
    })).not.toThrow()
  })
  it('builds the doc shell with the theme stylesheet + theme-init + theme.js', () => {
    const html = buildPreviewDoc({ theme: 'vanilla-base', body: '<main>x</main>' })
    expect(html).toContain('<link rel="stylesheet" href="/static/themes/vanilla-base/style.css?v=')
    expect(html).toContain("setAttribute('data-theme'")
    expect(html).toContain('<script src="/static/themes/vanilla-base/theme.js?v=')
    expect(html).toContain('<main>x</main>')
  })
  it('honors bodyClass, headExtra, and themeJs=false', () => {
    const html = buildPreviewDoc({ theme: 't', body: 'b', bodyClass: 'page-home', headExtra: '<style>.x{}</style>', themeJs: false })
    expect(html).toContain('<body class="page-home">')
    expect(html).toContain('<style>.x{}</style>')
    expect(html).not.toContain('theme.js')
  })

  // title escaping
  it('uses "Preview" as the default title', () => {
    const html = buildPreviewDoc({ theme: 't', body: '' })
    expect(html).toContain('<title>Preview</title>')
  })
  it('renders a custom title correctly', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', title: 'My Space' })
    expect(html).toContain('<title>My Space</title>')
  })
  it('escapes a title that contains a </title> injection attempt', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', title: '</title><base href="http://evil/">' })
    // the raw breakout string must NOT appear in the output
    expect(html).not.toContain('</title><base')
    // the < must be escaped
    expect(html).toContain('&lt;/title&gt;')
  })

  // mode: authoritative light/dark seed (preview follows the admin's mode)
  it('without mode, the preview embeds the parent storage choice', () => {
    const html = buildPreviewDoc({ theme: 't', body: '' })
    expect(html).not.toContain("localStorage.getItem")
    // No authoritative override embedded.
    expect(html).toMatch(/var m\s*=\s*null/)
  })
  it('mode:"dark" forces the preview to render dark (authoritative, beats localStorage)', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', mode: 'dark' })
    expect(html).toMatch(/var m\s*=\s*"dark"/)
    expect(html).toContain("setAttribute('data-theme'")
    // The parent supplies the fallback; opaque frames cannot read storage.
    expect(html).not.toContain("localStorage.getItem")
  })
  it('mode:"light" forces the preview to render light', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', mode: 'light' })
    expect(html).toMatch(/var m\s*=\s*"light"/)
  })

  // bodyClass escaping
  it('escapes a bodyClass containing a " that would break out of the attribute', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', bodyClass: 'a" onload="x' })
    expect(html).not.toContain('onload="x"')
    expect(html).toContain('&quot;')
  })

  // bodyAttrs: Record<string, string> — values are escaped, unescaped raw strings must not appear
  it('emits bodyAttrs on the body tag and escapes values containing "', () => {
    const html = buildPreviewDoc({
      theme: 't',
      body: '',
      bodyAttrs: { 'data-scope': 'a"x', 'data-density': 'comfy' },
    })
    expect(html).toContain('data-density="comfy"')
    expect(html).toContain('data-scope="a&quot;x"')
    expect(html).not.toContain('data-scope="a"x"')
  })
})

describe('usePreviewFrame', () => {
  beforeEach(() => { vi.restoreAllMocks() })
  it('POSTs the doc and points the BACK iframe at the token URL (after swap)', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => ({ token: 'TK' }) })))
    const { render, frontIs } = usePreviewFrame({ a, b })
    const p = render({ theme: 't', body: 'b' })
    await new Promise<void>((r) => setTimeout(r, 0))   // flush the fetch chain → onload registered + src set
    expect(b.value!.src).toContain('/api/preview/html/TK')
    expect(b.value!.getAttribute('sandbox')).toBe('allow-scripts')
    b.value!.dispatchEvent(new Event('load'))                // simulate the iframe finishing load
    await p
    expect(frontIs.value).toBe('B')                    // swapped: back (b) is now front
  })

  it('render resolves only AFTER the iframe swap completes', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => ({ token: 'TK' }) })))
    const { render, frontIs } = usePreviewFrame({ a, b })
    let resolved = false
    const p = render({ theme: 't', body: 'b' }).then(() => { resolved = true })
    await new Promise<void>((r) => setTimeout(r, 0))
    expect(frontIs.value).toBe('A')                    // not swapped yet
    expect(resolved).toBe(false)                       // render still pending — awaiting load
    b.value!.dispatchEvent(new Event('load'))
    await p
    expect(resolved).toBe(true)
    expect(frontIs.value).toBe('B')
  })

  it('falls back to a blob URL when the POST fails', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('down') }))
    vi.stubGlobal('URL', { ...URL, createObjectURL: vi.fn(() => 'blob:x') })
    const { render } = usePreviewFrame({ a, b })
    const p = render({ theme: 't', body: 'b' })
    await new Promise<void>((r) => setTimeout(r, 0))
    expect(b.value!.src).toContain('blob:x')
    expect(b.value!.getAttribute('sandbox')).toBe('allow-scripts')
    b.value!.dispatchEvent(new Event('load'))
    await p
  })

  // render() validates the /api/preview/html response against StorePreviewResponse
  // (vitest runs with contractMode.throwOnMismatch === true, matching dev). A
  // naive `const { token } = await res.json()` would happily set
  // back.src = '/api/preview/html/undefined' for this payload — falling back to
  // the blob URL instead proves validateResponse is actually wired into render(),
  // not just that a well-shaped response happens to work.
  it('a response that fails StorePreviewResponse validation falls through to the blob fallback, same as a network failure', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => ({ bogus: true }) })))
    vi.stubGlobal('URL', { ...URL, createObjectURL: vi.fn(() => 'blob:drift') })
    const spy = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { render } = usePreviewFrame({ a, b })
    const p = render({ theme: 't', body: 'b' })
    await new Promise<void>((r) => setTimeout(r, 0))
    expect(b.value!.src).toContain('blob:drift')
    b.value!.dispatchEvent(new Event('load'))
    await p
    spy.mockRestore()
  })

  it('renderToken points the back iframe at the token URL and swaps on load', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    const { renderToken, frontIs } = usePreviewFrame({ a, b })
    const p = renderToken('TK')
    await new Promise<void>(r => setTimeout(r, 0))
    expect(b.value!.src).toContain('/api/preview/html/TK')
    b.value!.dispatchEvent(new Event('load'))
    await p
    expect(frontIs.value).toBe('B')
  })

  // --- Overlapping-render race (no debounce upstream: FixturePreview's watchers,
  // SectionsEditor's discrete-pick bypass) ---
  it("settles both render() promises without hanging when the first call's fetch resolves after the second — the front buffer ends on the LATEST content", async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    type FetchResult = { ok: boolean; json: () => Promise<{ token: string }> }
    let resolveFirst!: (v: FetchResult) => void
    let resolveSecond!: (v: FetchResult) => void
    const fetchMock = vi.fn()
      .mockImplementationOnce(() => new Promise<FetchResult>((resolve) => { resolveFirst = resolve }))
      .mockImplementationOnce(() => new Promise<FetchResult>((resolve) => { resolveSecond = resolve }))
    vi.stubGlobal('fetch', fetchMock)
    const { render, frontIs } = usePreviewFrame({ a, b })

    const p1 = render({ theme: 't', body: 'first' })
    const p2 = render({ theme: 't', body: 'second' })
    await new Promise<void>((r) => setTimeout(r, 0))   // both calls reach `await fetch(...)`

    // The second (later) call wins the race — its fetch resolves first.
    resolveSecond({ ok: true, json: async () => ({ token: 'SECOND' }) })
    await new Promise<void>((r) => setTimeout(r, 0))   // render#2 reaches back.src + registers its load listener
    expect(b.value!.src).toContain('/api/preview/html/SECOND')

    // Simulate the single 'load' event a real browser fires for the winning navigation.
    b.value!.dispatchEvent(new Event('load'))

    // The FIRST call's fetch finally resolves — arriving after the swap already happened.
    resolveFirst({ ok: true, json: async () => ({ token: 'FIRST' }) })

    await Promise.race([
      Promise.all([p1, p2]),
      new Promise((_, reject) => setTimeout(() => reject(new Error('a render() promise hung')), 1000)),
    ])

    expect(frontIs.value).toBe('B')                              // swapped to the buffer holding the latest content
    expect(b.value!.src).toContain('/api/preview/html/SECOND')   // never clobbered by the stale FIRST token
  })

  it('revokes the previous fallback blob URL when a second backend-down render happens (no leak)', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('down') }))
    const createObjectURL = vi.fn().mockReturnValueOnce('blob:one').mockReturnValueOnce('blob:two')
    const revokeObjectURL = vi.fn()
    vi.stubGlobal('URL', { ...URL, createObjectURL, revokeObjectURL })
    const { render, frontIs } = usePreviewFrame({ a, b })

    // First render: back starts as `b` (frontIs === 'A').
    const p1 = render({ theme: 't', body: 'first' })
    await new Promise<void>((r) => setTimeout(r, 0))
    expect(b.value!.src).toContain('blob:one')
    b.value!.dispatchEvent(new Event('load'))
    await p1
    expect(frontIs.value).toBe('B')
    expect(revokeObjectURL).not.toHaveBeenCalled()

    // Second render: back is now `a` (frontIs flipped to 'B') — the prior blob (from
    // the first render) must be revoked before/at this second fallback render.
    const p2 = render({ theme: 't', body: 'second' })
    await new Promise<void>((r) => setTimeout(r, 0))
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:one')
    expect(a.value!.src).toContain('blob:two')
    a.value!.dispatchEvent(new Event('load'))
    await p2
    expect(frontIs.value).toBe('A')
  })

  it("aborts the previous render's in-flight fetch when a new render starts", async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    const fetchMock = vi.fn((_url: string, _init?: RequestInit) => new Promise<Response>(() => { /* never settles */ }))
    vi.stubGlobal('fetch', fetchMock)
    const { render } = usePreviewFrame({ a, b })

    void render({ theme: 't', body: 'first' })
    await new Promise<void>((r) => setTimeout(r, 0))
    const firstSignal = fetchMock.mock.calls[0]?.[1]?.signal
    expect(firstSignal?.aborted).toBe(false)

    void render({ theme: 't', body: 'second' })
    await new Promise<void>((r) => setTimeout(r, 0))
    expect(firstSignal?.aborted).toBe(true)
  })

  it('aborts the in-flight fetch and stops it from acting when the owning effect scope is disposed', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    const fetchMock = vi.fn((_url: string, _init?: RequestInit) => new Promise<Response>(() => { /* never settles */ }))
    vi.stubGlobal('fetch', fetchMock)

    const scope = effectScope()
    const { render } = scope.run(() => usePreviewFrame({ a, b }))!
    void render({ theme: 't', body: 'x' })
    await new Promise<void>((r) => setTimeout(r, 0))
    const signal = fetchMock.mock.calls[0]?.[1]?.signal
    expect(signal?.aborted).toBe(false)

    scope.stop()

    expect(signal?.aborted).toBe(true)
  })
})
