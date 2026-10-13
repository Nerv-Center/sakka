import { request } from './http-request'
import type { PreviewRequest, PreviewResult, ThemeExclusion } from './types'
import { TriggerBuildResponse as TriggerBuildResponseSchema, PreviewResult as PreviewResultSchema } from './generated'

// --- Build / Preview ---

export function triggerBuild(): Promise<{ status: string; theme_exclusions: ThemeExclusion[] }> {
  return request('/build', { method: 'POST' }, TriggerBuildResponseSchema)
}

export function preview(data: PreviewRequest): Promise<PreviewResult> {
  return request('/preview', {
    method: 'POST',
    body: JSON.stringify(data),
  }, PreviewResultSchema)
}

