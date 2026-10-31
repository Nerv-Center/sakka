/** Authoring-only table connections and candidate fetches; no endpoint or credential enters a document. */
import { Type } from '@sinclair/typebox'
import { request } from './http-request'
import { ConnectionInfo, SnapshotCandidate } from './generated'
import type { SourceTarget } from '../editor/visual/recovery'
import type { StartingSnapshot } from '../editor/visual/table-bindings'
export type { ConnectionInfo, SnapshotCandidate }
export type SnapshotRequest = { target: SourceTarget; bindingId: string; expectedConnectionRevision: string; startingSnapshot: StartingSnapshot | null }
const path = (space: string) => `/spaces/${encodeURIComponent(space)}/table-sources`
export const listTableSources = (space: string) => request(path(space), undefined, Type.Array(ConnectionInfo))
export const fetchTableSnapshot = (space: string, id: string, input: SnapshotRequest, signal?: AbortSignal) =>
  request(`${path(space)}/${encodeURIComponent(id)}/snapshot`, { method: 'POST', body: JSON.stringify(input), signal }, SnapshotCandidate)