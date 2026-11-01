import { test, expect } from './fixtures'
import { seedPortalSpace } from './_portal'

// Playwright runs a fully parallel file's beforeAll once per group of tests, and
// a worker that takes a second group runs it again on the server it already has.
test('seeding_a_portal_space_twice_on_one_server_reuses_the_space', async ({ request }) => {
  const sections = [{ id: 'text', name: 'Text', type: 'text', body: '<p>Text</p>' }]
  const first = await seedPortalSpace(request, 'Portal seed twice', [], sections)
  expect(await seedPortalSpace(request, 'Portal seed twice', [], sections)).toBe(first)
})
