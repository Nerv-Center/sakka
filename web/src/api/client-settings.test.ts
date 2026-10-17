import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import {
  getInstanceSettings, patchInstanceSettings,
  getScopedUserSettings, patchUserSettings,
  getSpaceScopedSettings, patchSpaceSettings,
  putInstanceSecret, deleteInstanceSecret,
  updateSettings, getUserPreferences, updateUserPreferences,
  updateSpaceSettings,
  exportSettings, importSettings,
  lastRestartRequired,
} from './client'
import type { SettingsExport } from './client'
import { SETTINGS_MANIFEST } from './generated/settings-manifest'

// ── Scoped settings client + legacy adapters ──
//
// Mocks the fetch layer (matching the pattern in invitations-client.test.ts)
// with one dispatcher covering every settings-family route, so a single
// legacy-adapter call that issues several sequential requests (secret
// writes, a PATCH, a final re-read) can be asserted against the full call
// log rather than a brittle single mocked response.

interface RecordedCall {
  url: string
  method: string
  body: unknown
}

const SPACE_STUB = { name: 'Tech', slug: 'tech', space_type: 'blog', visibility: 'public', category_count: 0 }
const USER_VALUES = { 'vim-mode': true, 'font-size': 14 }

// The real backend only ever reports restart_required for manifest keys
// flagged restart_required, and only when they were actually in the patch.
// Deriving it here (rather than a fixed stub value) lets tests exercise
// updateSettings({ base_url: ... }) and see a realistic response without
// hand-maintaining a duplicate of the manifest's restart-required set.
const RESTART_KEYS = SETTINGS_MANIFEST
  .filter(entry => entry.flags.includes('restart_required'))
  .map(entry => entry.key)

function stubFetch(): RecordedCall[] {
  const calls: RecordedCall[] = []
  const fn = vi.fn(async (url: string, opts?: RequestInit) => {
    const method = opts?.method ?? 'GET'
    const body = typeof opts?.body === 'string' ? JSON.parse(opts.body) : undefined
    calls.push({ url, method, body })

    let payload: unknown = {}
    if (url === '/api/settings') {
      payload = {
        config: {
          title: 'Tech', base_url: 'http://localhost',
          description: null, default_theme: null, posts_per_page: null,
          locale: null, date_format: null, default_license: null, default_visibility: null,
          editor: { tinymist_lsp: true },
          allow_custom_js: false, show_license_footer: true, show_license_badge: true,
        },
        themes: [], runtime_settings: {},
      }
    } else if (url.startsWith('/api/settings/instance/secrets/')) {
      payload = { values: {}, secrets_set: {} }
    } else if (url === '/api/settings/instance') {
      payload = method === 'PATCH'
        ? { values: {}, secrets_set: {}, restart_required: RESTART_KEYS.filter(k => body && k in body) }
        : { values: {}, secrets_set: {} }
    } else if (url === '/api/settings/user') {
      payload = method === 'PATCH'
        ? { values: USER_VALUES, restart_required: [] }
        : { values: USER_VALUES }
    } else if (url.startsWith('/api/settings/space/')) {
      payload = method === 'PATCH'
        ? { values: {}, restart_required: [] }
        : { values: {} }
    } else if (url.startsWith('/api/spaces/')) {
      payload = SPACE_STUB
    } else if (url === '/api/admin/settings/export') {
      payload = { version: 2, exported_at: 't', settings: {}, infra: {}, extra: {} }
    } else if (url === '/api/admin/settings/import') {
      payload = { imported: 1, skipped_secrets: 0 }
    }

    return {
      ok: true,
      status: 200,
      json: async () => payload,
      headers: new Headers(),
    } as Response
  })
  vi.stubGlobal('fetch', fn)
  return calls
}

let calls: RecordedCall[]
beforeEach(() => { calls = stubFetch() })
afterEach(() => vi.unstubAllGlobals())

function find(url: string, method: string): RecordedCall | undefined {
  return calls.find(c => c.url === url && c.method === method)
}

// ── New scoped primitives ──

describe('scoped settings primitives', () => {
  it('getInstanceSettings GETs /settings/instance', async () => {
    await getInstanceSettings()
    expect(find('/api/settings/instance', 'GET')).toBeTruthy()
  })

  it('patchInstanceSettings PATCHes /settings/instance with the raw patch', async () => {
    await patchInstanceSettings({ 'site.title': 'x' })
    expect(find('/api/settings/instance', 'PATCH')?.body).toEqual({ 'site.title': 'x' })
  })

  it('getScopedUserSettings GETs /settings/user', async () => {
    await getScopedUserSettings()
    expect(find('/api/settings/user', 'GET')).toBeTruthy()
  })

  it('patchUserSettings PATCHes /settings/user with the raw patch', async () => {
    await patchUserSettings({ 'vim-mode': 'true' })
    expect(find('/api/settings/user', 'PATCH')?.body).toEqual({ 'vim-mode': 'true' })
  })

  it('getSpaceScopedSettings GETs the escaped space-scoped path', async () => {
    await getSpaceScopedSettings('a b')
    expect(find('/api/settings/space/a%20b', 'GET')).toBeTruthy()
  })

  it('patchSpaceSettings PATCHes the space-scoped path with the raw patch', async () => {
    await patchSpaceSettings('tech', { theme: 'x' })
    expect(find('/api/settings/space/tech', 'PATCH')?.body).toEqual({ theme: 'x' })
  })

  it('putInstanceSecret PUTs the secret key with a {value} body', async () => {
    await putInstanceSecret('security.abuseipdb_key', 'k')
    expect(find('/api/settings/instance/secrets/security.abuseipdb_key', 'PUT')?.body).toEqual({ value: 'k' })
  })

  it('deleteInstanceSecret DELETEs the secret key with no body', async () => {
    await deleteInstanceSecret('security.abuseipdb_key')
    expect(find('/api/settings/instance/secrets/security.abuseipdb_key', 'DELETE')?.body).toBeUndefined()
  })
})

// ── updateSettings (legacy adapter over PATCH /settings/instance) ──

describe('updateSettings', () => {
  it('PATCHes non-secret fields under their manifest keys and PUTs a secret field, then re-reads getSettings', async () => {
    await updateSettings({ title: 'T', posts_per_page: 5, abuseipdb_key: 'k' })

    expect(find('/api/settings/instance', 'PATCH')?.body).toEqual({
      'site.title': 'T',
      'site.posts_per_page': 5,
    })
    expect(find('/api/settings/instance/secrets/security.abuseipdb_key', 'PUT')?.body).toEqual({ value: 'k' })
    expect(find('/api/settings', 'GET')).toBeTruthy()
  })

  it('routes an empty-string secret value to DELETE instead of PATCH/PUT', async () => {
    await updateSettings({ abuseipdb_key: '' })

    expect(find('/api/settings/instance/secrets/security.abuseipdb_key', 'DELETE')).toBeTruthy()
    expect(find('/api/settings/instance/secrets/security.abuseipdb_key', 'PUT')).toBeUndefined()
    expect(find('/api/settings/instance', 'PATCH')).toBeUndefined()
    expect(find('/api/settings', 'GET')).toBeTruthy()
    expect(lastRestartRequired.value).toEqual([])
  })

  it('routes mac_config through the PATCH map, not the secrets PUT endpoint', async () => {
    // mac_config is a policy document an admin must be able to read back
    // (AdminPrivate), not a write-only credential (Secret) — it rides the
    // ordinary instance PATCH, same as any other non-secret field.
    await updateSettings({ mac_config: '{"roles":{}}' })

    expect(find('/api/settings/instance', 'PATCH')?.body).toEqual({
      'security.mac_config': '{"roles":{}}',
    })
    expect(find('/api/settings/instance/secrets/security.mac_config', 'PUT')).toBeUndefined()
  })

  it('skips the PATCH call entirely when every field is undefined', async () => {
    await updateSettings({})
    expect(find('/api/settings/instance', 'PATCH')).toBeUndefined()
    expect(find('/api/settings', 'GET')).toBeTruthy()
  })

  it('throws a descriptive error for a field with no manifest mapping', async () => {
    // @ts-expect-error Exercise rejection of an unsupported field at runtime.
    await expect(updateSettings({ nonexistent_field: 'x' }))
      .rejects.toThrow(/nonexistent_field.*no settings-manifest mapping/)
  })
})

// ── lastRestartRequired (populated from the PATCH response) ──

describe('lastRestartRequired', () => {
  it('is set from the PATCH response when a save touches a restart-required key', async () => {
    await updateSettings({ base_url: 'https://x' })
    expect(lastRestartRequired.value).toEqual(['base_url'])
  })

  it('resets to [] on a subsequent save that touches no restart-required key', async () => {
    await updateSettings({ base_url: 'https://x' })
    expect(lastRestartRequired.value).toEqual(['base_url'])

    await updateSettings({ title: 'T' })
    expect(lastRestartRequired.value).toEqual([])
  })
})

// ── updateSpaceSettings (legacy adapter over PATCH /settings/space/{slug}) ──

describe('updateSpaceSettings', () => {
  it('translates an empty string to null and re-fetches the space', async () => {
    const result = await updateSpaceSettings('s', { description: '' })

    expect(find('/api/settings/space/s', 'PATCH')?.body).toEqual({ description: null })
    expect(find('/api/spaces/s', 'GET')).toBeTruthy()
    expect(result).toEqual(SPACE_STUB)
  })

  it('never nulls an empty name (name cannot be null)', async () => {
    await updateSpaceSettings('s', { name: '' })
    expect(find('/api/settings/space/s', 'PATCH')?.body).toEqual({ name: '' })
  })

  it('JSON-stringifies a sections array to the string the manifest Json type expects', async () => {
    await updateSpaceSettings('s', { sections: [{ type: 'hero' }] })
    expect(find('/api/settings/space/s', 'PATCH')?.body).toEqual({
      sections: JSON.stringify([{ type: 'hero' }]),
    })
  })

  it('skips undefined fields and passes defined non-empty values through as-is', async () => {
    await updateSpaceSettings('s', { theme: 'vanilla', description: undefined })
    expect(find('/api/settings/space/s', 'PATCH')?.body).toEqual({ theme: 'vanilla' })
  })
})

// ── User preferences (legacy adapters over the user-scoped endpoint) ──

describe('user preferences adapters', () => {
  it('getUserPreferences reads getScopedUserSettings and stringifies every value', async () => {
    const { preferences } = await getUserPreferences()
    expect(preferences).toEqual({ 'vim-mode': 'true', 'font-size': '14' })
  })

  it('updateUserPreferences PATCHes /settings/user then returns freshly re-read, stringified preferences', async () => {
    const { preferences } = await updateUserPreferences({ 'vim-mode': 'true' })

    expect(find('/api/settings/user', 'PATCH')?.body).toEqual({ 'vim-mode': 'true' })
    // Second call is the re-read (getUserPreferences -> getScopedUserSettings).
    expect(calls.filter(c => c.url === '/api/settings/user').length).toBe(2)
    expect(preferences).toEqual({ 'vim-mode': 'true', 'font-size': '14' })
  })
})

// ── Settings export / import v2 ──

describe('settings export/import v2', () => {
  it('exportSettings GETs the export endpoint', async () => {
    await exportSettings()
    expect(find('/api/admin/settings/export', 'GET')).toBeTruthy()
  })

  it('importSettings sends the full v2 object (version+settings+infra+extra)', async () => {
    const payload: SettingsExport = {
      version: 2, exported_at: 't',
      settings: { a: '1' }, infra: { b: '2' }, extra: { c: '3' },
    }
    await importSettings(payload)
    expect(find('/api/admin/settings/import', 'POST')?.body).toEqual(payload)
  })

  it('a v1 parsed file (no infra/extra) sends a payload without those keys', async () => {
    const v1 = { version: 1, exported_at: 't', settings: { a: '1' } } as SettingsExport
    await importSettings(v1)

    const body = find('/api/admin/settings/import', 'POST')?.body as Record<string, unknown>
    expect(body).toEqual({ version: 1, exported_at: 't', settings: { a: '1' } })
    expect(body).not.toHaveProperty('infra')
    expect(body).not.toHaveProperty('extra')
  })
})
