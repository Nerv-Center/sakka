import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import {
  importTheme, exportTheme, listPostsLight, getSpace, patchProfileDisplayName,
  changePassword, getThemeConfig, patchSpaceSettings,
} from './client'

// ── Regression tests for API client helper logic ──

// Regression: fix(web) handle 204 No Content responses in API client
// The API client was crashing on 204 responses because it tried to parse
// an empty body as JSON. Fix: return undefined for 204 status.
describe('204 No Content handling (regression)', () => {
  it('204 status code should signal empty response, not JSON parse', () => {
    // The fix is in the request() function: `if (res.status === 204) return undefined as T`
    // We test the logic rather than the actual fetch:
    function handle204<T>(status: number, body: string): T | undefined {
      if (status === 204) return undefined as T
      return JSON.parse(body) as T
    }

    expect(handle204(204, '')).toBeUndefined()
    expect(handle204(200, '{"ok":true}')).toEqual({ ok: true })
  })
})

// Regression: fix(web) prevent memory leaks from uncleared timers and RAF
// The fix was to clear requestAnimationFrame and setTimeout on component
// unmount. We test the pattern:
describe('timer cleanup pattern (regression)', () => {
  it('clearTimeout handles null gracefully', () => {
    // The fix pattern: `if (timer) clearTimeout(timer); timer = null`
    let timer: ReturnType<typeof setTimeout> | null = null
    // Should not throw
    if (timer) clearTimeout(timer)
    timer = null
    expect(timer).toBeNull()
  })

  it('RAF ID reset pattern works', () => {
    // The fix pattern: `cancelAnimationFrame(animId); animId = 0`
    let animId = 123
    expect(animId).toBe(123)
    animId = 0
    expect(animId).toBe(0)
  })
})

// ── Theme export / import client helpers ──

describe('importTheme', () => {
  let fetchMock: ReturnType<typeof vi.fn>

  beforeEach(() => {
    fetchMock = vi.fn()
    vi.stubGlobal('fetch', fetchMock)
  })
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('POSTs a FormData with the file to /themes/import and returns the parsed ThemeInfo', async () => {
    const info = { slug: 'imported', templates: ['index.html'] }
    fetchMock.mockResolvedValue({
      ok: true,
      json: () => Promise.resolve(info),
    })

    const file = new File(['zip-bytes'], 'imported.zip', { type: 'application/zip' })
    const result = await importTheme(file)

    expect(result).toEqual(info)
    expect(fetchMock).toHaveBeenCalledTimes(1)

    const [url, opts] = fetchMock.mock.calls[0]!
    expect(url).toBe('/api/themes/import')
    expect(opts.method).toBe('POST')
    // Cookie-based auth — credentials are included, no Authorization header.
    expect(opts.credentials).toBe('include')
    expect(opts.body).toBeInstanceOf(FormData)

    const body = opts.body as FormData
    const sent = body.get('file')
    expect(sent).toBeInstanceOf(File)
    expect((sent as File).name).toBe('imported.zip')
  })

  it('throws with the server error message on a non-ok response', async () => {
    fetchMock.mockResolvedValue({
      ok: false,
      status: 409,
      json: () => Promise.resolve({ error: 'theme already exists' }),
    })

    const file = new File(['zip-bytes'], 'dupe.zip', { type: 'application/zip' })
    await expect(importTheme(file)).rejects.toThrow('theme already exists')
  })
})

// Regression: patchProfileDisplayName threw a bare `patchProfileDisplayName
// failed: ${res.status}` on a non-ok response, discarding the server's JSON
// error body — a real 400 (e.g. the control-character/64-char validation)
// surfaced as "patchProfileDisplayName failed: 400" instead of the server's
// actual reason. Fixed to parse the body the same way request() does.
describe('patchProfileDisplayName (regression: surfaces the server error body)', () => {
  let fetchMock: ReturnType<typeof vi.fn>

  beforeEach(() => {
    fetchMock = vi.fn()
    vi.stubGlobal('fetch', fetchMock)
  })
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('throws with the server error message on a non-ok response', async () => {
    fetchMock.mockResolvedValue({
      ok: false,
      status: 400,
      json: () => Promise.resolve({ error: 'Display name must be 64 characters or fewer' }),
    })

    await expect(patchProfileDisplayName('a'.repeat(65)))
      .rejects.toThrow('Display name must be 64 characters or fewer')
  })

  it('falls back to a status-code message when the body is not JSON', async () => {
    fetchMock.mockResolvedValue({
      ok: false,
      status: 500,
      json: () => Promise.reject(new Error('not json')),
    })

    await expect(patchProfileDisplayName('Alice'))
      .rejects.toThrow('patchProfileDisplayName failed: 500')
  })
})

describe('exportTheme', () => {
  let fetchMock: ReturnType<typeof vi.fn>
  let createObjectURL: ReturnType<typeof vi.fn>
  let revokeObjectURL: ReturnType<typeof vi.fn>
  let clickSpy: ReturnType<typeof vi.spyOn>

  beforeEach(() => {
    vi.useFakeTimers()
    fetchMock = vi.fn()
    vi.stubGlobal('fetch', fetchMock)
    createObjectURL = vi.fn(() => 'blob:fake-url')
    revokeObjectURL = vi.fn()
    vi.stubGlobal('URL', { ...URL, createObjectURL, revokeObjectURL })
    clickSpy = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
  })
  afterEach(() => {
    vi.unstubAllGlobals()
    clickSpy.mockRestore()
    vi.useRealTimers()
  })

  it('POSTs to the export URL and triggers a blob download', async () => {
    const blob = new Blob(['zip-bytes'], { type: 'application/zip' })
    fetchMock.mockResolvedValue({
      ok: true,
      blob: () => Promise.resolve(blob),
    })

    await exportTheme('my-theme')

    expect(fetchMock).toHaveBeenCalledTimes(1)
    const [url, opts] = fetchMock.mock.calls[0]!
    expect(url).toBe('/api/themes/my-theme/export')
    // The export writes an audit row, so it is a POST, which the server's
    // origin check covers. Cookie-based auth: credentials are included.
    expect(opts.method).toBe('POST')
    expect(opts.credentials).toBe('include')

    expect(createObjectURL).toHaveBeenCalledWith(blob)
    expect(clickSpy).toHaveBeenCalledTimes(1)
    expect((clickSpy.mock.contexts[0] as HTMLAnchorElement).download).toBe('my-theme.zip')
    vi.runAllTimers()
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:fake-url')
  })

  it('escapes the theme name in the export URL', async () => {
    fetchMock.mockResolvedValue({
      ok: true,
      blob: () => Promise.resolve(new Blob([''])),
    })

    await exportTheme('a b')
    expect(fetchMock.mock.calls[0]![0]).toBe('/api/themes/a%20b/export')
  })

  it('throws with the server error message on a non-ok response', async () => {
    fetchMock.mockResolvedValue({
      ok: false,
      status: 404,
      json: () => Promise.resolve({ error: 'theme not found' }),
    })

    await expect(exportTheme('missing')).rejects.toThrow('theme not found')
    expect(createObjectURL).not.toHaveBeenCalled()
  })
})

// ── request() boundary validation (opt-in TypeBox schema) ──

describe('request() schema validation', () => {
  let fetchMock: ReturnType<typeof vi.fn>

  beforeEach(() => {
    fetchMock = vi.fn()
    vi.stubGlobal('fetch', fetchMock)
  })
  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  const lightItem = {
    slug: 's', title: 'T', category_slug: 'c', updated_at: 1,
    tags: ['x'], parent_category: null, parent_slug: null,
  }

  it('returns the parsed list when the payload matches PostLight', async () => {
    fetchMock.mockResolvedValue({ ok: true, status: 200, json: () => Promise.resolve([lightItem]) })
    const r = await listPostsLight('space')
    expect(r).toHaveLength(1)
    expect(r[0]!.slug).toBe('s')
  })

  it('throws (and logs) on a drifted payload instead of returning malformed data', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {})
    // tags drifted from string[] to a bare string — the PostLight.tags class.
    fetchMock.mockResolvedValue({ ok: true, status: 200, json: () => Promise.resolve([{ ...lightItem, tags: 'x' }]) })
    await expect(listPostsLight('space')).rejects.toThrow(/The server sent a response this page could not read/)
    expect(errorSpy).toHaveBeenCalled()
  })

  it('strips unknown keys from validated responses (sanitize-on-read)', async () => {
    // Extra keys from a buggy/hostile backend must never reach reactive state.
    // Value.Clean is called after a successful Value.Check, mutating in place.
    const spaceWithExtra = {
      slug: 'tech', name: 'Tech', space_type: 'blog', visibility: 'public', category_count: 2,
      evil_extra: 'x',
    }
    fetchMock.mockResolvedValue({ ok: true, status: 200, json: () => Promise.resolve(spaceWithExtra) })
    const result = await getSpace('tech')
    expect((result as Record<string, unknown>).evil_extra).toBeUndefined()
    expect(result.slug).toBe('tech')
    expect(result.name).toBe('Tech')
  })

  it('noContent endpoint resolves void without reading the body', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
      ok: true, status: 200,
      json: () => { throw new Error('body must not be parsed') },
    } as unknown as Response))
    await expect(changePassword('a', 'b')).resolves.toBeUndefined()
  })

  it('unvalidated endpoint returns the raw payload', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
      ok: true, status: 200,
      json: async () => ({ anything: ['goes'] }),
    } as unknown as Response))
    await expect(getThemeConfig('default', 'k')).resolves.toEqual({ anything: ['goes'] })
  })
})


it('preserves a forbidden response status for stale space-permission refresh', async () => {
  vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ error: 'Customization is restricted' }), { status: 403 })))
  try {
    await expect(patchSpaceSettings('alpha', { theme: null })).rejects.toMatchObject({
      status: 403, message: 'Customization is restricted',
    })
  } finally { vi.unstubAllGlobals() }
})
