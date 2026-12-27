import { expect, it, vi } from 'vitest'
import { getThemeManifest } from './theme-manifest'
import { getCard } from './card-payload'
import { getSection } from './section-payload'
import { request } from './http-request'
import { ThemeManifest, CardPayload, SectionPayload } from './generated'

vi.mock('./http-request', () => ({ request: vi.fn() }))

it.each([
  ['manifest', getThemeManifest, ThemeManifest],
  ['cards/a%2Fb%3F', getCard, CardPayload],
  ['sections/a%2Fb%3F', getSection, SectionPayload],
] as const)('encodes the path, passes the schema and propagates errors for %s', async (path, read, schema) => {
  const error = new Error('Request failed')
  vi.mocked(request).mockReset().mockRejectedValueOnce(error)
  await expect(read('my theme', 'a/b?')).rejects.toBe(error)
  expect(request).toHaveBeenCalledExactlyOnceWith(`/themes/my%20theme/${path}`, {}, schema)
})
