import { request } from './http-request'
import type { PreviewRequest, PreviewResult, ThemeExclusion } from './types'
import { BuildOperation as BuildOperationSchema, PreviewResult as PreviewResultSchema } from './generated'

// --- Build / Preview ---

export async function triggerBuild(): Promise<{ status: string; theme_exclusions: ThemeExclusion[] }> {
  let operation = await request('/build', { method: 'POST' }, BuildOperationSchema)
  while (operation.status === 'queued' || operation.status === 'building') {
    await new Promise(resolve => setTimeout(resolve, 1000))
    operation = await request(`/build/${encodeURIComponent(operation.id)}`, { cache: 'no-store' }, BuildOperationSchema)
  }
  if (operation.status !== 'succeeded' || !operation.result) {
    throw new Error(operation.error || 'Build failed. Check the server logs.')
  }
  return { status: 'ok', theme_exclusions: operation.result.theme_exclusions }
}

export function preview(data: PreviewRequest): Promise<PreviewResult> {
  return request('/preview', {
    method: 'POST',
    body: JSON.stringify(data),
  }, PreviewResultSchema)
}

