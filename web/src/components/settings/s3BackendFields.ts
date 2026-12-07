/**
 * The S3 settings a media backend form edits. The key inputs never show the
 * stored keys, so a blank key means "keep the stored key".
 */
export interface S3Fields {
  endpoint: string
  bucket: string
  region: string
  publicUrl: string
  accessKey: string
  secretKey: string
  pathStyle: boolean
}

/** A setting an S3 backend cannot start without. */
export type S3RequiredField = 'endpoint' | 'bucket' | 'accessKey' | 'secretKey' | 'publicUrl'

// The order the server checks them in.
const REQUIRED: readonly S3RequiredField[] = ['endpoint', 'bucket', 'accessKey', 'secretKey', 'publicUrl']

export function emptyS3Fields(): S3Fields {
  return { endpoint: '', bucket: '', region: '', publicUrl: '', accessKey: '', secretKey: '', pathStyle: false }
}

/** Whether a required setting is blank in the form. */
export function isBlank(fields: S3Fields, field: S3RequiredField): boolean {
  return !fields[field].trim()
}

/**
 * The required settings left blank, in the order the server checks them. A
 * blank key counts as set when the backend already has that key stored.
 */
export function missingS3Fields(
  fields: S3Fields,
  stored: { hasAccessKey: boolean, hasSecretKey: boolean },
): S3RequiredField[] {
  return REQUIRED.filter(field => {
    if (field === 'accessKey' && stored.hasAccessKey) return false
    if (field === 'secretKey' && stored.hasSecretKey) return false
    return isBlank(fields, field)
  })
}
