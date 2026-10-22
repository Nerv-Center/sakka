import { request } from './http-request'
import type { PreviewRequest, PreviewResult, ThemeExclusion } from './types'
import { BuildOperation as BuildOperationSchema, PreviewResult as PreviewResultSchema } from './generated'

// --- Build / Preview ---

type BuildOutcome = { status: string; theme_exclusions: ThemeExclusion[] }

/** Starts a rebuild and waits for its result; throws when it failed. */
export async function triggerBuild(): Promise<BuildOutcome> {
  return settle(await request('/build', { method: 'POST' }, BuildOperationSchema))
}

/** Waits for the result of a rebuild the server already started, such as
 *  the one a settings save names in its `build_id`; throws when it failed. */
export async function waitForBuild(id: string): Promise<BuildOutcome> {
  return settle(await buildStatus(id))
}

function buildStatus(id: string) {
  return request(`/build/${encodeURIComponent(id)}`, { cache: 'no-store' }, BuildOperationSchema)
}

async function settle(operation: Awaited<ReturnType<typeof buildStatus>>): Promise<BuildOutcome> {
  while (operation.status === 'queued' || operation.status === 'building') {
    await new Promise(resolve => setTimeout(resolve, 1000))
    operation = await buildStatus(operation.id)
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
