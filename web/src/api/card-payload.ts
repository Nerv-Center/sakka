import type { CardPayload } from './client'
import { CardPayload as CardPayloadSchema } from './generated'
import { request } from './http-request'

const e = encodeURIComponent

export const getCard = (theme: string, key: string): Promise<CardPayload> =>
  request(`/themes/${e(theme)}/cards/${e(key)}`, {}, CardPayloadSchema)
