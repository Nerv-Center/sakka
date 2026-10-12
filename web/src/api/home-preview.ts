import { request } from './http-request'
import { noContent } from './validate'

const e = encodeURIComponent

export function previewHomeSections(sections: Record<string, unknown>[], theme?: string): Promise<void> {
  const q = theme ? `?theme=${e(theme)}` : ''
  return request(`/home-sections/preview${q}`, {
    method: 'POST',
    body: JSON.stringify({ sections }),
  }, noContent)
}

