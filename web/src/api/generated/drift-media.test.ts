// Drift tests for the media/stats domain's GENERATED API contracts. Same
// pattern as drift.test.ts: these assert the failure modes a hand-written
// validation layer would have caught (missing field, retyped field,
// malformed nested object, additive forward-compat) - now against the
// schemas generated from the Rust structs.
//
// Note: plain Option<T> fields are optional AND nullable in the generated
// contract (schemars models serde's deserialization laxity for Option<T>
// uniformly, regardless of skip_serializing_if), so missing-field rejection
// is only asserted for genuinely-required fields.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  MediaEntry, SpaceMediaEntry, AdminMediaEntry, MediaUsage,
  BulkDeleteResponse, MoveMediaResponse, BulkMoveResponse,
  SetVisibilityResponse, MigrateResponse, MediaConfigResponse, StatsResponse,
} from './index'

describe('MediaEntry (listMedia, uploadMedia)', () => {
  const valid = { name: 'photo.jpg', size: 2048, url: '/media/photo.jpg' }
  it('accepts a complete payload', () => {
    expect(Value.Check(MediaEntry, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { name: _n, ...drifted } = valid
    expect(Value.Check(MediaEntry, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(MediaEntry, { ...valid, size: '2048' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(MediaEntry, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('AdminMediaEntry (listAdminMedia)', () => {
  const valid = {
    filename: 'blog/photo.jpg', content_type: 'image/jpeg', size: 2048,
    sha256: 'abc123', uploaded_at: 1700000000, uploaded_by: 1,
    uploaded_by_name: 'alice', url: '/media/blog/photo.jpg',
    backend: 'local', backend_kind: 'local', is_private: false,
    used_in: { count: 0, posts: [] },
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(AdminMediaEntry, valid)).toBe(true)
  })
  it('accepts a minimal payload (uploaded_by/uploaded_by_name omitted - legacy rows with no DB owner)', () => {
    const { uploaded_by: _u, uploaded_by_name: _n, ...minimal } = valid
    expect(Value.Check(AdminMediaEntry, minimal)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { sha256: _s, ...drifted } = valid
    expect(Value.Check(AdminMediaEntry, drifted)).toBe(false)
  })
  it('rejects a retyped field and an out-of-enum backend_kind', () => {
    expect(Value.Check(AdminMediaEntry, { ...valid, size: '2048' })).toBe(false)
    expect(Value.Check(AdminMediaEntry, { ...valid, backend_kind: 'ftp' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(AdminMediaEntry, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('MediaConfigResponse', () => {
  const backend = {
    name: 'local', type: 'local', endpoint: null, bucket: null, region: null,
    public_url: null, path_style: false, has_access_key: false, has_secret_key: false, loaded: true,
    upload_available: false,
  }
  const valid = {
    default_backend: 'local',
    selected_upload_backend: 'local',
    upload_default: null,
    private_upload_default: null,
    private_upload_default_with_s3: null,
    backends: [backend],
    s3_available: false,
    restart_required: ['local'],
  }
  it('requires an effective upload default field even when no backend is available', () => {
    const { upload_default: _u, ...drifted } = valid
    expect(Value.Check(MediaConfigResponse, drifted)).toBe(false)
  })
  it('requires the private upload default even when there is none', () => {
    const { private_upload_default: _p, ...drifted } = valid
    expect(Value.Check(MediaConfigResponse, drifted)).toBe(false)
  })
  it('requires the private upload default under an S3 default even when there is none', () => {
    const { private_upload_default_with_s3: _p, ...drifted } = valid
    expect(Value.Check(MediaConfigResponse, drifted)).toBe(false)
  })
  it('requires each backend to report upload availability', () => {
    const { upload_available: _u, ...drifted } = backend
    expect(Value.Check(MediaConfigResponse, { ...valid, backends: [drifted] })).toBe(false)
  })
  it('accepts a complete payload', () => {
    expect(Value.Check(MediaConfigResponse, valid)).toBe(true)
  })
  it('rejects a response without the restart list', () => {
    const { restart_required: _r, ...drifted } = valid
    expect(Value.Check(MediaConfigResponse, drifted)).toBe(false)
  })
  it('rejects a backend row without the loaded flag', () => {
    const { loaded: _l, ...drifted } = backend
    expect(Value.Check(MediaConfigResponse, { ...valid, backends: [drifted] })).toBe(false)
  })
  it('accepts a minimal backend row (nullable fields omitted)', () => {
    const { endpoint: _e, bucket: _b, region: _r, public_url: _p, ...minimalBackend } = backend
    expect(Value.Check(MediaConfigResponse, { ...valid, backends: [minimalBackend] })).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { s3_available: _s, ...drifted } = valid
    expect(Value.Check(MediaConfigResponse, drifted)).toBe(false)
  })
  it('rejects a malformed nested backend row (the TypeBox fidelity win)', () => {
    expect(Value.Check(MediaConfigResponse, { ...valid, backends: [{ ...backend, path_style: 'no' }] })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(MediaConfigResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('StatsResponse (getStats)', () => {
  const disk = {
    media_bytes: 100, content_bytes: 200, output_bytes: 50, db_bytes: 10,
    total_bytes: 360, disk_free: 5000, upload_cap_bytes: null, upload_bytes: 375,
  }
  const media_types = { images: 80, video: 20, audio: 0, other: 0 }
  const valid = {
    disk, media_types, media_file_count: 3,
    backends: [{ name: 'local', file_count: 3, total_bytes: 100 }],
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(StatsResponse, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { media_file_count: _m, ...drifted } = valid
    expect(Value.Check(StatsResponse, drifted)).toBe(false)
  })
  it('rejects a malformed nested disk object (the TypeBox fidelity win)', () => {
    expect(Value.Check(StatsResponse, { ...valid, disk: { ...disk, upload_bytes: '375' } })).toBe(false)
  })
  it('accepts a database size that was not measured (null)', () => {
    expect(Value.Check(StatsResponse, { ...valid, disk: { ...disk, db_bytes: null } })).toBe(true)
  })
  it('accepts folder sizes and free space that were not measured (null)', () => {
    const unmeasured = { media_bytes: null, content_bytes: null, output_bytes: null, disk_free: null }
    expect(Value.Check(StatsResponse, { ...valid, disk: { ...disk, ...unmeasured } })).toBe(true)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(StatsResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

// ── Flat/container shapes — slim pairs (accept-complete + a discriminating rejection). ──

describe('SpaceMediaEntry (listSpaceMedia)', () => {
  const valid = { filename: 'blog/photo.jpg', url: '/media/blog/photo.jpg', size: 2048, content_type: 'image/jpeg', is_private: false }
  it('accepts a complete payload', () => {
    expect(Value.Check(SpaceMediaEntry, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SpaceMediaEntry, { ...valid, is_private: 'no' })).toBe(false)
  })
})

describe('MediaUsage (getMediaUsage)', () => {
  const valid = { space: 'blog', category: 'posts', slug: 'hello', title: 'Hello', in_draft: false }
  it('accepts a complete payload', () => {
    expect(Value.Check(MediaUsage, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(MediaUsage, { ...valid, title: 42 })).toBe(false)
  })
})

describe('BulkDeleteResponse (bulkDeleteMedia)', () => {
  const valid = { deleted: ['a.jpg'], failed: [{ filename: 'b.jpg', error: 'not found', status: 404 }] }
  it('accepts a complete payload', () => {
    expect(Value.Check(BulkDeleteResponse, valid)).toBe(true)
  })
  it('rejects a malformed nested failure row', () => {
    expect(Value.Check(BulkDeleteResponse, { ...valid, failed: [{ filename: 'b.jpg' }] })).toBe(false)
  })
})

describe('MoveMediaResponse (moveMedia)', () => {
  const valid = { entry: { name: 'blog/photo.jpg', size: 2048, url: '/media/blog/photo.jpg' } }
  it('accepts a complete payload', () => {
    expect(Value.Check(MoveMediaResponse, valid)).toBe(true)
  })
  it('rejects a malformed nested entry', () => {
    expect(Value.Check(MoveMediaResponse, { entry: { ...valid.entry, size: '2048' } })).toBe(false)
  })
})

describe('BulkMoveResponse (bulkMoveMedia)', () => {
  const valid = { moved: [{ from: 'a.jpg', to: 'blog/a.jpg' }], failed: [] as { filename: string; error: string; status: number }[] }
  it('accepts the envelope with db_sync_error present or omitted (Option fields are optional and nullable)', () => {
    expect(Value.Check(BulkMoveResponse, valid)).toBe(true)
    expect(Value.Check(BulkMoveResponse, { ...valid, db_sync_error: null })).toBe(true)
    expect(Value.Check(BulkMoveResponse, { ...valid, db_sync_error: 'resync needed' })).toBe(true)
  })
  it('rejects a malformed nested moved row', () => {
    expect(Value.Check(BulkMoveResponse, { ...valid, moved: [{ from: 'a.jpg' }] })).toBe(false)
  })
})

describe('SetVisibilityResponse (setMediaVisibility)', () => {
  const valid = { is_private: true }
  it('accepts a complete payload', () => {
    expect(Value.Check(SetVisibilityResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SetVisibilityResponse, { is_private: 'yes' })).toBe(false)
  })
})

describe('MigrateResponse (migrateMedia)', () => {
  const valid = { migrated: 3, skipped: 0, failed: [] as { filename: string; error: string; status: number }[] }
  it('accepts total_bytes present (dry-run), null, or omitted (Option fields are optional and nullable)', () => {
    expect(Value.Check(MigrateResponse, valid)).toBe(true)
    expect(Value.Check(MigrateResponse, { ...valid, total_bytes: 4096 })).toBe(true)
    expect(Value.Check(MigrateResponse, { ...valid, total_bytes: null })).toBe(true)
  })
  it('rejects a malformed nested failure row', () => {
    expect(Value.Check(MigrateResponse, { ...valid, failed: [{ filename: 'x.jpg', error: 42 }] })).toBe(false)
  })
})
