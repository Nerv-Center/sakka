import { test, expect } from './fixtures'
import { apiFetch, purgePost, seedPost } from './_helpers'
import { removePortalPosts, seedPortalSpace } from './_portal'

// Playwright runs a fully parallel file's beforeAll once per group of tests, and
// a worker that takes a second group runs it again on the server it already has.
test('seeding_a_portal_space_twice_on_one_server_reuses_the_space', async ({ request }) => {
  const sections = [{ id: 'text', name: 'Text', type: 'text', body: '<p>Text</p>' }]
  const first = await seedPortalSpace(request, 'Portal seed twice', [], sections)
  expect(await seedPortalSpace(request, 'Portal seed twice', [], sections)).toBe(first)
})

// A failed beforeAll leaves afterAll with a slug it never set, or a space it never made.
test('removing_posts_from_a_space_that_was_never_made_does_nothing', async () => {
  await removePortalPosts('', ['portal-seed-absent'])
  await removePortalPosts('portal-seed-no-such-space', ['portal-seed-absent'])
})

test('removing_posts_from_a_space_deletes_them', async ({ request }) => {
  const slug = await seedPortalSpace(request, 'Portal seed remove', [], [])
  await seedPost('portal-seed-removed', 'Removed', { space: slug })
  const post = `/api/spaces/${slug}/general/posts/portal-seed-removed`
  expect((await request.get(post)).status()).toBe(200)

  await removePortalPosts(slug, ['portal-seed-removed'])

  expect((await request.get(post)).status()).toBe(404)
})

// A space that does not exist answers 404, the same as a hidden one, so a purge
// there finds nothing to delete.
test('purging_a_post_from_a_space_that_does_not_exist_finds_nothing', async () => {
  const removed = await apiFetch('/spaces/portal-seed-no-such-space/general/posts/portal-seed-absent', { method: 'DELETE' })
  expect(removed.status).toBe(404)
  await purgePost('portal-seed-absent', { space: 'portal-seed-no-such-space' })
})
