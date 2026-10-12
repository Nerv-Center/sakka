import { test, expect } from './fixtures'
import { deletePost } from './_helpers'

test('Duplicate opens a private draft without changing the published source', async ({ page, request }) => {
  const slug = `duplicate-${Date.now()}`
  const posts = '/api/spaces/example/general/posts'
  const created = await request.post(posts, { data: {
    slug, title: 'Published source', body: '= Original body', draft: false,
    visibility: 'public', sticky: true, tags: ['release-check'],
  } })
  expect(created.ok()).toBe(true)
  let copySlug = ''
  try {
    await page.goto(`/_kanri/write/example/general/${slug}`)
    await page.getByTestId('head-title').click()
    await page.getByTestId('head-title-input').fill('Current unsaved title')
    await page.getByTestId('head-title-input').press('Enter')
    await page.getByTestId('head-menu-trigger').click()
    const copyResponse = page.waitForResponse(response => response.url().endsWith(posts) && response.request().method() === 'POST')
    await page.getByTestId('head-menu-duplicate').click()
    const response = await copyResponse
    expect(response.ok()).toBe(true)
    copySlug = (await response.json()).slug
    expect(copySlug).not.toBe(slug)
    await expect(page).toHaveURL(new RegExp(`/example/general/${copySlug}$`))
    await expect(page.getByTestId('head-title')).toHaveText('Current unsaved title (copy)')
    const copy = await (await request.get(`${posts}/${copySlug}`)).json()
    expect(copy).toMatchObject({ title: 'Current unsaved title (copy)', draft: true, visibility: 'private', sticky: false, tags: ['release-check'] })
    expect(copy.body).toContain('Original body')
    expect(copy.publish_at ?? null).toBeNull()
    const source = await (await request.get(`${posts}/${slug}`)).json()
    expect(source).toMatchObject({ title: 'Published source', draft: false, visibility: 'public', sticky: true })
  } finally {
    if (copySlug) await deletePost(copySlug)
    await deletePost(slug)
  }
})

test('post create, read, list and update agree on modification milliseconds', async ({ request }) => {
  const slug = `timestamp-${Date.now()}`
  const posts = '/api/spaces/example/general/posts'
  const before = Date.now() - 1000
  try {
    const response = await request.post(posts, { data: { slug, title: 'Timestamp', body: '= Timestamp', draft: true } })
    expect(response.ok()).toBe(true)
    const created = await response.json()
    expect(created.modified).toBeGreaterThanOrEqual(before)
    expect(created.modified).toBeLessThanOrEqual(Date.now() + 1000)
    const read = await (await request.get(`${posts}/${slug}`)).json()
    const list = await (await request.get('/api/spaces/example/posts')).json()
    expect(read.modified).toBe(created.modified)
    expect(list.find((post: { slug: string }) => post.slug === slug).modified).toBe(created.modified)
    const updated = await request.put(`${posts}/${slug}`, { data: { title: 'Updated timestamp' } })
    expect(updated.ok()).toBe(true)
    const saved = await updated.json()
    expect(saved.modified).toBeGreaterThanOrEqual(created.modified)
    expect(saved.modified).toBeLessThanOrEqual(Date.now() + 1000)
    const nextList = await (await request.get('/api/spaces/example/posts')).json()
    expect(nextList.find((post: { slug: string }) => post.slug === slug).modified).toBe(saved.modified)
  } finally {
    await deletePost(slug)
  }
})
