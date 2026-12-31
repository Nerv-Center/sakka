import { LogsResponse } from './generated'
import { request } from './http-request'

export type { LogsResponse } from './generated'
export type LogRow = LogsResponse['entries'][number]
export type LogCategoryName = LogRow['category']
export type LogSeverityName = LogRow['severity']
export type LogDays = 1 | 7 | 30 | 90

export interface LogsParams {
  list?: string
  cursor?: string
  days: LogDays
  category?: LogCategoryName
  severities?: LogSeverityName[]
  q?: string
  order: 'desc' | 'asc'
  totals?: boolean
}

export function logsQuery(params: LogsParams): string {
  const query = new URLSearchParams()
  if (params.list) query.set('list', params.list)
  if (params.cursor) query.set('cursor', params.cursor)
  query.set('days', String(params.days))
  if (params.category) query.set('category', params.category)
  if (params.severities?.length) query.set('severity', params.severities.join(','))
  const search = params.q?.trim()
  if (search) query.set('q', search)
  query.set('order', params.order)
  if (params.totals) query.set('totals', '1')
  return `?${query}`
}

export const listLogs = (params: LogsParams, signal?: AbortSignal) =>
  request(`/admin/logs${logsQuery(params)}`, { signal }, LogsResponse)
