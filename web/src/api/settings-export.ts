// Settings export and import. Kept out of client.ts: the export contract
// embeds the whole home Portal document, and only the General settings page,
// which loads with its route, needs it.
import { request } from './http-request'
import {
  SettingsExport as SettingsExportSchema,
  ImportResult as ImportResultSchema,
} from './generated'

export interface SettingsExport {
  version: number
  exported_at: string
  settings: Record<string, string>
  /** Store::Toml instance keys (base_url, editor.tinymist_lsp). Absent from
   *  a v1 export, or a v2 export produced before this field existed. */
  infra?: Record<string, string>
  /** Non-manifest KV keys carried through untouched. Absent from a v1
   *  export, or an older v2 export produced before this field existed. */
  extra?: Record<string, string>
}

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
export function importSettings(data: SettingsExport): Promise<ImportResult> {
  return request('/admin/settings/import', {
    method: 'POST',
    body: JSON.stringify(data),
  }, ImportResultSchema)
}
