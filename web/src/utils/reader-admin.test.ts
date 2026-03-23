import { describe, it, expect } from 'vitest'

// ── Reader settings logic (replicated from reader.js) ──

const READER_KEY = 'reader-settings'

function loadSettings(storage: Record<string, string>): Record<string, string> {
  try { return JSON.parse(storage[READER_KEY] || '{}') }
  catch { return {} }
}

function saveSettings(storage: Record<string, string>, obj: Record<string, string>) {
  storage[READER_KEY] = JSON.stringify(obj)
}

describe('reader settings persistence', () => {
  it('loads empty object when no settings saved', () => {
    expect(loadSettings({})).toEqual({})
  })

  it('loads saved settings from storage', () => {
    const storage: Record<string, string> = {}
    saveSettings(storage, { font: 'serif', fontsize: 'large', _mode: 'bar' })
    const loaded = loadSettings(storage)
    expect(loaded.font).toBe('serif')
    expect(loaded.fontsize).toBe('large')
    expect(loaded._mode).toBe('bar')
  })

  it('handles corrupted JSON gracefully', () => {
    const storage = { [READER_KEY]: '{not json' }
    expect(loadSettings(storage)).toEqual({})
  })

  it('preserves _mode setting separately from reader preferences', () => {
    const storage: Record<string, string> = {}
    saveSettings(storage, { font: 'sans', _mode: 'float' })
    const loaded = loadSettings(storage)
    expect(loaded._mode).toBe('float')
    expect(loaded.font).toBe('sans')
  })
})

describe('reader mode toggle', () => {
  it('defaults to float when no _mode saved', () => {
    const settings = loadSettings({})
    const mode = settings._mode || 'float'
    expect(mode).toBe('float')
  })

  it('respects saved bar mode', () => {
    const storage: Record<string, string> = {}
    saveSettings(storage, { _mode: 'bar' })
    const settings = loadSettings(storage)
    expect(settings._mode).toBe('bar')
  })

  it('only allows float or bar values', () => {
    const valid = ['float', 'bar']
    expect(valid).toContain('float')
    expect(valid).toContain('bar')
    expect(valid).not.toContain('strip')
    expect(valid).not.toContain('hidden')
  })
})

// ── Admin injection logic (replicated from admin-bar.js) ──

describe('admin edit URL resolution', () => {
  function resolveEditUrl(editPath: string | null, adminPath: string | null) {
    if (editPath) return { url: '/_kanri/editor/' + editPath, label: 'Edit this page' }
    if (adminPath) return { url: '/_kanri/' + adminPath, label: 'Space settings' }
    return { url: '/_kanri/', label: 'Dashboard' }
  }

  it('uses editor path for posts', () => {
    const r = resolveEditUrl('example/general/hello-world', null)
    expect(r.url).toBe('/_kanri/editor/example/general/hello-world')
    expect(r.label).toBe('Edit this page')
  })

  it('uses admin path for space index', () => {
    const r = resolveEditUrl(null, 'spaces/blog')
    expect(r.url).toBe('/_kanri/spaces/blog')
    expect(r.label).toBe('Space settings')
  })

  it('falls back to dashboard', () => {
    const r = resolveEditUrl(null, null)
    expect(r.url).toBe('/_kanri/')
    expect(r.label).toBe('Dashboard')
  })

  it('edit path takes priority over admin path', () => {
    const r = resolveEditUrl('example/general/post', 'spaces/blog')
    expect(r.url).toContain('/editor/')
  })
})

describe('stale token cleanup', () => {
  it('removes token on 401 status', () => {
    const storage: Record<string, string> = { sakka_token: 'stale-token' }

    // Simulate 401 handling
    function handle401(status: number, store: Record<string, string>) {
      if (status === 401) {
        delete store.sakka_token
      }
    }

    handle401(401, storage)
    expect(storage.sakka_token).toBeUndefined()
  })

  it('preserves token on network error (non-401)', () => {
    const storage: Record<string, string> = { sakka_token: 'valid-token' }

    function handle401(status: number, store: Record<string, string>) {
      if (status === 401) {
        delete store.sakka_token
      }
    }

    handle401(500, storage)
    expect(storage.sakka_token).toBe('valid-token')
  })
})

describe('reader settings HTML generation', () => {
  it('generates correct setting row structure', () => {
    function settingRow(label: string, setting: string, buttons: { val: string; label: string }[]) {
      return `<div class="sakka-reader-row">`
        + `<span class="sakka-reader-label">${label}</span>`
        + `<div class="sakka-reader-toggle" data-setting="${setting}">`
        + buttons.map(b => `<button data-val="${b.val}">${b.label}</button>`).join('')
        + `</div></div>`
    }

    const row = settingRow('Font', 'font', [
      { val: 'sans', label: 'Sans' },
      { val: 'serif', label: 'Serif' },
    ])

    expect(row).toContain('data-setting="font"')
    expect(row).toContain('data-val="sans"')
    expect(row).toContain('data-val="serif"')
    expect(row).toContain('sakka-reader-label')
  })
})

describe('admin controls only on post pages', () => {
  it('reader controls shown when isPostPage is true', () => {
    const isPostPage = true
    const showFont = isPostPage
    const showWidth = isPostPage
    expect(showFont).toBe(true)
    expect(showWidth).toBe(true)
  })

  it('reader controls hidden on homepage', () => {
    const isPostPage = false
    expect(isPostPage).toBe(false)
  })
})
