import type { SectionPayload } from './client'
import { SectionPayload as SectionPayloadSchema } from './generated'
import { request } from './http-request'

const e = encodeURIComponent

export const getSection = (theme: string, key: string): Promise<SectionPayload> =>
  request(`/themes/${e(theme)}/sections/${e(key)}`, {}, SectionPayloadSchema)
