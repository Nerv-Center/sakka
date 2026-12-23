// --- Media Config ---

export interface BackendConfigResponse {
  name: string
  type: string
  endpoint?: string | null
  bucket?: string | null
  region?: string | null
  public_url?: string | null
  path_style: boolean
  has_access_key: boolean
  has_secret_key: boolean
  /** Whether the running server loaded this backend at startup. False for a
   *  backend added since; a restart loads it. */
  loaded: boolean
  upload_available: boolean
}

export interface MediaConfigResponse {
  default_backend: string
  selected_upload_backend: string
  upload_default: string | null
  /** The default for uploads to private spaces. Null when there is none. */
  private_upload_default: string | null
  /** The default for uploads to private spaces while the upload default is an S3 storage. Null when there is none. */
  private_upload_default_with_s3: string | null
  backends: BackendConfigResponse[]
  s3_available: boolean
  /** Backends saved since the server started: added or changed ones, then
   *  removed ones the server still uses. Empty after a restart. */
  restart_required: string[]
}

export interface UpsertBackendConfig {
  name: string
  type: string
  endpoint?: string
  bucket?: string
  region?: string
  access_key?: string
  secret_key?: string
  public_url?: string
  path_style?: boolean
}

export interface DeleteBackendRequest {
  name: string
}
