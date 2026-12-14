import { test, expect, type APIRequestContext } from './fixtures'

// A theme's edits are stored on the server, not in its files. Duplicate,
// Export and Import must carry them with the files.

const SOURCE = 'e2e-copies-source'
const DUPLICATE = 'e2e-copies-duplicate'
const IMPORTED = 'e2e-copies-imported'
const ACCENT = '#0f766e'

async function accentOverride(request: APIRequestContext, theme: string): Promise<string | undefined> {
  const res = await request.get(`/api/themes/${theme}/tokens?scope=default`)
  expect(res.ok()).toBe(true)
  return ((await res.json()) as { overrides: Record<string, string> }).overrides['color.accent']
}

test.describe('Theme copies keep their edits', () => {
  test.afterAll(async ({ request }) => {
    for (const slug of [SOURCE, DUPLICATE, IMPORTED]) await request.delete(`/api/themes/${slug}`)
  })

  test('duplicate, export and import carry an accent edit', async ({ request }) => {
    expect((await request.post('/api/themes', { data: { name: SOURCE, from: 'vanilla-base' } })).ok()).toBe(true)
    const saved = await request.put(`/api/themes/${SOURCE}/tokens?scope=default`, {
      data: { light: { 'color.accent': ACCENT }, dark: {} },
    })
    expect(saved.ok()).toBe(true)

    const duplicated = await request.post('/api/themes', {
      data: { name: DUPLICATE, from: SOURCE, copy_settings: true },
    })
    expect(duplicated.ok()).toBe(true)
    expect(await accentOverride(request, DUPLICATE)).toBe(ACCENT)

    const exported = await request.post(`/api/themes/${SOURCE}/export`)
    expect(exported.ok()).toBe(true)
    const archive = await exported.body()
    expect(archive.includes('theme-settings.json')).toBe(true)

    const imported = await request.post('/api/themes/import', {
      multipart: { file: { name: `${IMPORTED}.zip`, mimeType: 'application/zip', buffer: archive } },
    })
    expect(imported.ok()).toBe(true)
    expect(await accentOverride(request, IMPORTED)).toBe(ACCENT)
  })
})
