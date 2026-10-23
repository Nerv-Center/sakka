import { test, expect } from './fixtures'

// The theme editor previews a theme with its built stylesheet, so a theme
// must have one as soon as it is created, duplicated or imported.

const CREATED = 'e2e-stylesheet-new'
const IMPORTED = 'e2e-stylesheet-imported'

test.describe('Theme stylesheets', () => {
  test.afterAll(async ({ request }) => {
    for (const slug of [CREATED, IMPORTED]) await request.delete(`/api/themes/${slug}`)
  })

  test('a new or imported theme has its stylesheet at once', async ({ request }) => {
    const created = await request.post('/api/themes', { data: { name: CREATED, from: 'vanilla-base' } })
    expect(created.ok()).toBe(true)
    expect((await request.get(`/static/themes/${CREATED}/style.css`)).status()).toBe(200)

    const exported = await request.get(`/api/themes/${CREATED}/export`)
    expect(exported.ok()).toBe(true)
    const imported = await request.post('/api/themes/import', {
      multipart: {
        file: { name: `${IMPORTED}.zip`, mimeType: 'application/zip', buffer: await exported.body() },
      },
    })
    expect(imported.ok()).toBe(true)
    expect((await request.get(`/static/themes/${IMPORTED}/style.css`)).status()).toBe(200)
  })
})
