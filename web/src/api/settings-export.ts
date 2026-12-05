// Settings export and import. Kept out of client.ts: the export contract
// embeds the whole home Portal document, and only the General settings page,
// which loads with its route, needs it.
import { request } from './http-request'
import {
  SettingsExport as SettingsExportSchema,
  ImportResult as ImportResultSchema,
} from './generated'
import type { SettingsExport } from './generated'

export type { SettingsExport }

/** A parsed export file as the engine's import reads it: `version` and
 *  `settings` are required; a v1 file has no `infra` or `extra`, and an
 *  older file has no `home`. */
export type SettingsImport = Pick<SettingsExport, 'version' | 'settings'>
  & Partial<Pick<SettingsExport, 'exported_at' | 'infra' | 'extra' | 'home'>>

export interface ImportResult {
  imported: number
  /** Secret/Internal-flagged (or legacy-secret-prefixed) keys stripped
   *  rather than written. */
  skipped_secrets: number
}

export function exportSettings(): Promise<SettingsExport> {
  return request('/admin/settings/export', {}, SettingsExportSchema)
}

/** Sends the full parsed export through, including `infra`/`extra` when
 *  present. A v1 file simply lacks those keys on the parsed object, which
 *  JSON.stringify omits from the request body rather than sending them as
 *  empty maps — matching what the backend's v1/v2 import path tolerates. */
export function importSettings(data: SettingsImport): Promise<ImportResult> {
  return request('/admin/settings/import', {
    method: 'POST',
    body: JSON.stringify(data),
  }, ImportResultSchema)
}
