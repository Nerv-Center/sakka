import { test, expect } from '@playwright/test'

const API = '/api'

test.describe('Image Remixes', () => {
  test.describe.configure({ mode: 'serial' })

  test.beforeEach(async ({ page }) => {
    // Clean up test remixes via listing + delete
    const res = await page.request.get(`${API}/admin/remixes/by-file/hello-world.jpg`)
    if (res.ok()) {
      const remixes = await res.json()
      for (const r of remixes) {
        await page.request.delete(`${API}/admin/remixes/${r.id}`).catch(() => {})
      }
    }
  })

  test('full CRUD lifecycle via API', async ({ page }) => {
    // Create
    const createRes = await page.request.post(`${API}/admin/remixes`, {
      data: { filename: 'hello-world.jpg', label: 'face crop', transforms: { focal: '30% 20%' } },
    })
    expect(createRes.ok()).toBe(true)
    const created = await createRes.json()
    expect(created.filename).toBe('hello-world.jpg')
    expect(created.label).toBe('face crop')
    const id = created.id

    // Get
    const getRes = await page.request.get(`${API}/admin/remixes/${id}`)
    expect(getRes.ok()).toBe(true)
    const fetched = await getRes.json()
    expect(fetched.label).toBe('face crop')

    // List by file
    const listRes = await page.request.get(`${API}/admin/remixes/by-file/hello-world.jpg`)
    expect(listRes.ok()).toBe(true)
    const list = await listRes.json()
    expect(list.length).toBeGreaterThanOrEqual(1)
    expect(list.some((r: { id: number }) => r.id === id)).toBe(true)

    // Update
    const updateRes = await page.request.put(`${API}/admin/remixes/${id}`, {
      data: { label: 'updated crop', transforms: { focal: '70% 80%' } },
    })
    expect(updateRes.ok()).toBe(true)
    const updated = await updateRes.json()
    expect(updated.label).toBe('updated crop')

    // Usage (empty — no spaces reference this)
    const usageRes = await page.request.get(`${API}/admin/remixes/${id}/usage`)
    expect(usageRes.ok()).toBe(true)
    const usage = await usageRes.json()
    expect(usage.spaces).toHaveLength(0)

    // Delete
    const deleteRes = await page.request.delete(`${API}/admin/remixes/${id}`)
    expect(deleteRes.ok()).toBe(true)

    // Verify gone
    const goneRes = await page.request.get(`${API}/admin/remixes/${id}`)
    expect(goneRes.status()).toBe(404)
  })

  test('API rejects invalid focal point format', async ({ page }) => {
    const res = await page.request.post(`${API}/admin/remixes`, {
      data: { filename: 'photo.jpg', label: 'bad', transforms: { focal: 'invalid' } },
    })
    expect(res.ok()).toBe(false)
    expect(res.status()).toBe(400)
  })

  test('API rejects out-of-range focal point', async ({ page }) => {
    const res = await page.request.post(`${API}/admin/remixes`, {
      data: { filename: 'photo.jpg', label: 'bad', transforms: { focal: '150% 50%' } },
    })
    expect(res.ok()).toBe(false)
    expect(res.status()).toBe(400)
  })

  test('API accepts empty transforms', async ({ page }) => {
    const res = await page.request.post(`${API}/admin/remixes`, {
      data: { filename: 'photo.jpg', label: 'placeholder', transforms: {} },
    })
    expect(res.ok()).toBe(true)
    const created = await res.json()
    // Clean up
    await page.request.delete(`${API}/admin/remixes/${created.id}`)
  })

  test('list by file returns empty for unknown file', async ({ page }) => {
    const res = await page.request.get(`${API}/admin/remixes/by-file/nonexistent.jpg`)
    expect(res.ok()).toBe(true)
    const list = await res.json()
    expect(list).toHaveLength(0)
  })

  test('remix editor page loads for a file', async ({ page }) => {
    // Create a remix first so the page has something to show
    const createRes = await page.request.post(`${API}/admin/remixes`, {
      data: { filename: 'test-remix.jpg', label: 'e2e test remix', transforms: { focal: '50% 50%' } },
    })
    const created = await createRes.json()

    await page.goto('/_kanri/admin/media/remix/test-remix.jpg')

    // Should show the remix label in the sidebar
    await expect(page.getByText('e2e test remix')).toBeVisible({ timeout: 5000 })

    // Should show the filename in the top bar
    await expect(page.getByText('test-remix.jpg')).toBeVisible()

    // Clean up
    await page.request.delete(`${API}/admin/remixes/${created.id}`)
  })

  test('remix editor shows empty state when no remixes', async ({ page }) => {
    await page.goto('/_kanri/admin/media/remix/no-remixes-here.jpg')
    await expect(page.getByText('No remixes yet')).toBeVisible({ timeout: 5000 })
  })
})
