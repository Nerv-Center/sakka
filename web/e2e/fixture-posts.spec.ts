import { test, expect } from './fixtures'
import { seedPost, deletePost } from './_helpers'

test('reseeding a post repeatedly cannot reuse stale live or trashed content', async ({ request }) => {
  const slug = 'reseed-regression'
  try {
    for (let revision = 1; revision <= 3; revision++) {
      const body = `Revision ${revision}`
      await seedPost(slug, `Fixture ${revision}`, { body })
      const response = await request.get(`/api/spaces/example/general/posts/${slug}`)
      expect(response.ok(), await response.text()).toBe(true)
      expect(await response.json()).toMatchObject({ title: `Fixture ${revision}`, body: expect.stringContaining(body) })
    }
  } finally { await deletePost(slug) }
})
