import { expect, type APIRequestContext, type APIResponse, type Response } from '@playwright/test'
import type { BuildOperation } from '../src/api/generated'

/** Follow the accepted operation; HTTP 202 does not mean publication finished. */
export async function finishBuild(request: APIRequestContext, accepted: APIResponse | Response): Promise<BuildOperation> {
  expect(accepted.status(), await accepted.text()).toBe(202)
  return finishBuildId(request, (await accepted.json() as BuildOperation).id)
}

/** Follow a build by id, such as the one a settings save names in `build_id`. */
export async function finishBuildId(request: APIRequestContext, id: string): Promise<BuildOperation> {
  let operation!: BuildOperation
  await expect.poll(async () => {
    const response = await request.get(`/api/build/${encodeURIComponent(id)}`)
    expect(response.ok(), await response.text()).toBe(true)
    operation = await response.json() as BuildOperation
    expect(operation.id).toBe(id)
    return operation.status
  }, { timeout: 60_000, intervals: [100, 250, 500, 1000], message: `Build ${id} must finish` })
    .toMatch(/^(succeeded|failed)$/)
  return operation
}

/** Submit once and require successful publication, including build diagnostics. */
export async function rebuild(request: APIRequestContext): Promise<BuildOperation> {
  const operation = await finishBuild(request, await request.post('/api/build'))
  expect(operation.status, JSON.stringify(operation)).toBe('succeeded')
  expect(operation.result).toBeDefined()
  expect(operation.result).not.toBeNull()
  return operation
}
