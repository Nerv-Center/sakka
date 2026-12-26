import { afterEach, expect, it, vi } from 'vitest'
import { getSpaceScopedSettings } from './client'

afterEach(() => vi.unstubAllGlobals())

it('keeps what making a space private changes through the response schema', async () => {
  const private_change = { leaves_s3: true, private_uploads_refused: false, s3_files: 3 }
  vi.stubGlobal('fetch', async () => ({
    ok: true,
    status: 200,
    json: async () => ({ values: {}, private_change }),
    headers: new Headers(),
  }) as Response)
  expect((await getSpaceScopedSettings('news')).private_change).toEqual(private_change)
})
