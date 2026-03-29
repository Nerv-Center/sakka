import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __filename = fileURLToPath(import.meta.url)
const __dirname = dirname(__filename)

const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`
const MODULE_NAME = 'e2e-test-module'

function adminToken(): string {
  const state = JSON.parse(
    readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'),
  )
  const origin = state.origins?.find((o: { origin: string }) => o.origin.includes('localhost'))
  const entry = origin?.localStorage?.find((e: { name: string }) => e.name === 'sakka_token')
  if (!entry) throw new Error('No sakka_token found in auth state')
  return entry.value as string
}

async function adminDelete(path: string) {
  await fetch(`${API}${path}`, {
    method: 'DELETE',
    headers: { Authorization: `Bearer ${adminToken()}` },
  }).catch(() => {})
}

test.describe('Library', () => {
  test.afterAll(async () => {
    // Clean up test module if it exists (use Node.js fetch to avoid disposed context)
    await adminDelete(`/lib/${MODULE_NAME}`)
  })

  test('library page loads with scaffold module', async ({ page }) => {
    await page.goto('/_kanri/library')
    await expect(page.getByRole('heading', { name: 'Library' })).toBeVisible()
    // Scaffold includes helpers.typ
    await expect(page.getByText('helpers.typ')).toBeVisible()
    await expect(page.getByText('greet')).toBeVisible()
  })

  test('create a new module via UI', async ({ page }) => {
    await page.goto('/_kanri/library')
    await expect(page.getByRole('heading', { name: 'Library' })).toBeVisible()

    // Open create form
    await page.getByRole('button', { name: 'New Module' }).click()
    await page.getByPlaceholder('e.g. callout').fill(MODULE_NAME)
    await page.getByRole('button', { name: 'Create' }).click()

    // Verify it appears in the list
    await expect(page.getByText(`${MODULE_NAME}.typ`)).toBeVisible({ timeout: 5000 })
  })

  test('open module editor and verify content loads', async ({ page }) => {
    // Ensure module exists
    await page.request.put(`${API}/lib/${MODULE_NAME}`, {
      data: { content: '#let test-fn() = [Test output]' },
    })

    await page.goto(`/_kanri/library/${MODULE_NAME}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('test-fn')

    // Verify exports are detected (badge in toolbar, not the editor content)
    await expect(page.locator('.text-\\[10px\\]', { hasText: 'test-fn' })).toBeVisible()
  })

  test('edit and save module content', async ({ page }) => {
    await page.request.put(`${API}/lib/${MODULE_NAME}`, {
      data: { content: '#let old-func() = [old]' },
    })

    await page.goto(`/_kanri/library/${MODULE_NAME}`)
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })

    // Clear and type new content
    const editor = page.locator('.cm-content')
    await editor.click()
    await page.keyboard.press('Control+a')
    await page.keyboard.type('#let new-func() = [new content]')

    // Save via Ctrl+S
    await page.keyboard.press('Control+s')
    await expect(page.getByText('saved')).toBeVisible({ timeout: 5000 })

    // Verify persistence by reloading
    await page.reload()
    await expect(page.locator('.cm-editor')).toBeVisible({ timeout: 10_000 })
    await expect(page.locator('.cm-content')).toContainText('new-func')
  })

  test('scaffold helpers.typ is importable in preview', async ({ request }) => {
    const res = await request.post(`${API}/preview`, {
      data: { body: '#import "helpers.typ": greet\n#greet("Sakka")' },
    })
    expect(res.ok()).toBeTruthy()
    const json = await res.json()
    expect(json.html).toContain('Hello,')
    expect(json.html).toContain('Sakka')
  })

  test('user module is importable in preview', async ({ request }) => {
    // Create a test module
    await request.put(`${API}/lib/${MODULE_NAME}`, {
      data: { content: '#let e2e-greet(name) = [Hi, #name from lib!]' },
    })

    const res = await request.post(`${API}/preview`, {
      data: { body: `#import "${MODULE_NAME}.typ": e2e-greet\n#e2e-greet("World")` },
    })
    expect(res.ok()).toBeTruthy()
    const json = await res.json()
    expect(json.html).toContain('Hi,')
    expect(json.html).toContain('World from lib!')
  })

  test('library API CRUD cycle', async ({ request }) => {
    const name = 'crud-test'

    // Create
    const createRes = await request.put(`${API}/lib/${name}`, {
      data: { content: '#let hello() = [world]' },
    })
    expect(createRes.ok()).toBeTruthy()
    const created = await createRes.json()
    expect(created.name).toBe(name)
    expect(created.exports).toContain('hello')

    // Read
    const getRes = await request.get(`${API}/lib/${name}`)
    expect(getRes.ok()).toBeTruthy()
    const got = await getRes.json()
    expect(got.content).toContain('#let hello')

    // List
    const listRes = await request.get(`${API}/lib`)
    expect(listRes.ok()).toBeTruthy()
    const list = await listRes.json()
    expect(list.some((m: { name: string }) => m.name === name)).toBeTruthy()

    // Delete
    const delRes = await request.delete(`${API}/lib/${name}`)
    expect(delRes.ok()).toBeTruthy()

    // Verify deleted
    const afterDel = await request.get(`${API}/lib/${name}`)
    expect(afterDel.status()).toBe(404)
  })

  test('delete module from library page', async ({ page }) => {
    // Create a module to delete
    await page.request.put(`${API}/lib/to-delete`, {
      data: { content: '#let temp() = [temp]' },
    })

    await page.goto('/_kanri/library')
    await expect(page.getByText('to-delete.typ')).toBeVisible({ timeout: 5000 })

    // Click delete — accept the confirmation dialog
    page.once('dialog', dialog => dialog.accept())
    const row = page.locator('[data-module="to-delete"]')
    await row.getByRole('button', { name: 'Delete' }).click()

    await expect(page.getByText('to-delete.typ')).not.toBeVisible({ timeout: 5000 })
  })

  test('sidebar has Library link', async ({ page }) => {
    await page.goto('/_kanri/dashboard')
    const libLink = page.getByRole('link', { name: 'Library' })
    await expect(libLink).toBeVisible()
    await libLink.click()
    await expect(page).toHaveURL(/\/_kanri\/library/)
  })

  // --- Bundles & Packages ---

  test('GET /api/bundles returns catalog', async ({ request }) => {
    const res = await request.get(`${API}/bundles`)
    expect(res.ok()).toBeTruthy()
    const bundles = await res.json()
    expect(bundles.length).toBeGreaterThanOrEqual(5)
    // Verify each bundle has expected fields
    for (const b of bundles) {
      expect(b.slug).toBeTruthy()
      expect(b.name).toBeTruthy()
      expect(b.description).toBeTruthy()
      expect(b.package).toBeTruthy()
      expect(b.version).toBeTruthy()
      expect(b.template).toContain('@preview/')
      expect(typeof b.installed).toBe('boolean')
    }
  })

  test('install bundle via API and verify in lib', async ({ request }) => {
    // Get the catalog
    const bundlesRes = await request.get(`${API}/bundles`)
    const bundles = await bundlesRes.json()
    const bundle = bundles.find((b: any) => b.slug === 'datify')
    expect(bundle).toBeTruthy()

    // Install via the existing lib endpoint
    const installRes = await request.put(`${API}/lib/${bundle.slug}`, {
      data: { content: bundle.template },
    })
    expect(installRes.ok()).toBeTruthy()

    // Verify it shows in lib
    const libRes = await request.get(`${API}/lib/${bundle.slug}`)
    expect(libRes.ok()).toBeTruthy()
    const mod = await libRes.json()
    expect(mod.content).toContain('@preview/datify')

    // Verify bundle now shows installed
    const afterRes = await request.get(`${API}/bundles`)
    const after = await afterRes.json()
    const installed = after.find((b: any) => b.slug === 'datify')
    expect(installed.installed).toBe(true)

    // Cleanup
    await request.delete(`${API}/lib/datify`)
  })

  test('browse tab shows bundles and search input', async ({ page }) => {
    await page.goto('/_kanri/library')
    await expect(page.getByRole('heading', { name: 'Library' })).toBeVisible()

    // Switch to Browse tab
    await page.getByRole('button', { name: 'Browse & Install' }).click()

    // Recommended section loads
    await expect(page.getByText('Recommended for Blogs')).toBeVisible({ timeout: 10_000 })

    // At least one bundle card is visible
    await expect(page.getByText('Note Me')).toBeVisible()

    // Typst Universe section with search input
    await expect(page.getByText('Typst Universe')).toBeVisible()
    await expect(page.getByPlaceholder('Search packages...')).toBeVisible()
  })

  test('install bundle through Browse tab UI', async ({ page }) => {
    // Ensure datify is not installed
    await page.request.delete(`${API}/lib/datify`).catch(() => {})

    await page.goto('/_kanri/library')
    await expect(page.getByRole('heading', { name: 'Library' })).toBeVisible()

    // Switch to Browse tab
    await page.getByRole('button', { name: 'Browse & Install' }).click()
    await expect(page.getByText('Recommended for Blogs')).toBeVisible({ timeout: 10_000 })

    // Find the Datify card and install
    const datifyCard = page.locator('[data-bundle="datify"]')
    await datifyCard.getByRole('button', { name: 'Install' }).click()

    // Should show "Installed" after install
    await expect(datifyCard.getByText('Installed')).toBeVisible({ timeout: 5_000 })

    // Switch to My Modules — datify should appear
    await page.getByRole('button', { name: 'My Modules' }).click()
    await expect(page.getByText('datify.typ')).toBeVisible()

    // Cleanup
    await page.request.delete(`${API}/lib/datify`)
  })

  test('freeze and unfreeze bundle via API', async ({ request }) => {
    // Install datify first
    const bundlesRes = await request.get(`${API}/bundles`)
    const bundles = await bundlesRes.json()
    const bundle = bundles.find((b: any) => b.slug === 'datify')
    await request.put(`${API}/lib/${bundle.slug}`, {
      data: { content: bundle.template },
    })

    // Freeze
    const freezeRes = await request.put(`${API}/bundles/datify/freeze`, {
      data: { frozen: true },
    })
    expect(freezeRes.ok()).toBeTruthy()
    const freezeBody = await freezeRes.json()
    expect(freezeBody.frozen).toBe(true)

    // Verify frozen state in bundles list
    const afterFreeze = await request.get(`${API}/bundles`)
    const frozenBundle = (await afterFreeze.json()).find((b: any) => b.slug === 'datify')
    expect(frozenBundle.frozen).toBe(true)

    // Verify the @frozen comment is in the file
    const libRes = await request.get(`${API}/lib/datify`)
    const mod = await libRes.json()
    expect(mod.content).toContain('// @frozen')

    // Unfreeze
    const unfreezeRes = await request.put(`${API}/bundles/datify/freeze`, {
      data: { frozen: false },
    })
    expect(unfreezeRes.ok()).toBeTruthy()

    // Verify unfrozen
    const afterUnfreeze = await request.get(`${API}/bundles`)
    const unfrozenBundle = (await afterUnfreeze.json()).find((b: any) => b.slug === 'datify')
    expect(unfrozenBundle.frozen).toBe(false)

    // Verify @frozen comment removed
    const libRes2 = await request.get(`${API}/lib/datify`)
    const mod2 = await libRes2.json()
    expect(mod2.content).not.toContain('// @frozen')

    // Cleanup
    await request.delete(`${API}/lib/datify`)
  })

  test('bundles API returns update_available and installed_version', async ({ request }) => {
    // Install datify
    const bundlesRes = await request.get(`${API}/bundles`)
    const bundles = await bundlesRes.json()
    const bundle = bundles.find((b: any) => b.slug === 'datify')
    await request.put(`${API}/lib/${bundle.slug}`, {
      data: { content: bundle.template },
    })

    // Check installed bundle has version info
    const afterRes = await request.get(`${API}/bundles`)
    const after = (await afterRes.json()).find((b: any) => b.slug === 'datify')
    expect(after.installed).toBe(true)
    expect(after.installed_version).toBeTruthy()
    expect(typeof after.update_available).toBe('boolean')
    expect(typeof after.frozen).toBe('boolean')

    // Cleanup
    await request.delete(`${API}/lib/datify`)
  })
})
