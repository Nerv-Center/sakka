// Drift tests for the git/versions/remotes domain's GENERATED API contracts.
// Same pattern as drift.test.ts: these assert the failure modes a
// hand-written validation layer would have caught (missing field, retyped
// field, additive forward-compat) - now against the schemas generated from
// the Rust structs.
//
// Note: plain Option<T> fields are optional in the generated contract, so
// missing-field rejection is only asserted for genuinely-required fields.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  GitStatusResponse, GitConfigResponse, GitRemoteInfo, GitRemoteStatus, GitRemoteSyncResponse,
  VersionEntry, VersionContent, RestoreResponse, SyncResponse, RemoteDeleteResponse,
} from './index'

describe('GitStatusResponse (/api/git/status)', () => {
  const valid = {
    enabled: true, initialized: true, remote_configured: true,
    remote_url: 'https://example.com/repo.git', unpushed_count: 2, total_versions: 10,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(GitStatusResponse, valid)).toBe(true)
  })
  it('accepts remote_url as null or omitted (author/editor roles never receive the URL)', () => {
    expect(Value.Check(GitStatusResponse, { ...valid, remote_url: null })).toBe(true)
    const { remote_url: _r, ...withoutUrl } = valid
    expect(Value.Check(GitStatusResponse, withoutUrl)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { initialized: _i, ...drifted } = valid
    expect(Value.Check(GitStatusResponse, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(GitStatusResponse, { ...valid, unpushed_count: '2' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(GitStatusResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('GitConfigResponse (/api/git/config)', () => {
  const valid = {
    enabled: true, remote_url: 'https://example.com/repo.git',
    auth_method: 'token', username: 'deploy', has_token: true,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(GitConfigResponse, valid)).toBe(true)
  })
  it('accepts remote_url/auth_method/username as null or omitted (unconfigured remote)', () => {
    expect(Value.Check(GitConfigResponse, { ...valid, remote_url: null, auth_method: null, username: null })).toBe(true)
    const { remote_url: _r, auth_method: _a, username: _u, ...minimal } = valid
    expect(Value.Check(GitConfigResponse, minimal)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { has_token: _h, ...drifted } = valid
    expect(Value.Check(GitConfigResponse, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(GitConfigResponse, { ...valid, enabled: 'yes' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(GitConfigResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('GitRemoteInfo (/api/admin/git-remotes)', () => {
  const valid = {
    codename: 'public', remote_url: 'https://example.com/repo.git', auth_method: 'token',
    username: 'deploy', has_token: true, assigned_spaces: 2, created_at: 1700000000, updated_at: 1700100000,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(GitRemoteInfo, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { codename: _c, ...drifted } = valid
    expect(Value.Check(GitRemoteInfo, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(GitRemoteInfo, { ...valid, has_token: 'yes' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(GitRemoteInfo, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('GitRemoteStatus (/api/admin/git-remotes/status)', () => {
  const valid = {
    codename: 'public', initialized: true, has_remote: true, unpushed_count: 0, total_versions: 5,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(GitRemoteStatus, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { has_remote: _h, ...drifted } = valid
    expect(Value.Check(GitRemoteStatus, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(GitRemoteStatus, { ...valid, unpushed_count: 'zero' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(GitRemoteStatus, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('GitRemoteSyncResponse (/api/admin/git-remotes/:codename/sync)', () => {
  const valid = { success: true, message: "Synced 'public' to remote" }
  it('accepts a complete payload', () => {
    expect(Value.Check(GitRemoteSyncResponse, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { success: _s, ...drifted } = valid
    expect(Value.Check(GitRemoteSyncResponse, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(GitRemoteSyncResponse, { ...valid, success: 'true' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(GitRemoteSyncResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

// ── Flat trivial responses — slim pairs ─────────────────────────────────

describe('VersionEntry (/api/git/history/:space/:category/:slug)', () => {
  const valid = {
    id: 'a1b2c3d', full_id: 'a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2',
    message: 'Update post', note: 'Fixed a typo', timestamp: '2026-07-19T12:00:00Z',
  }
  it('accepts a complete payload, and note as null or omitted (skip_serializing_if drops it from the wire)', () => {
    expect(Value.Check(VersionEntry, valid)).toBe(true)
    expect(Value.Check(VersionEntry, { ...valid, note: null })).toBe(true)
    const { note: _n, ...withoutNote } = valid
    expect(Value.Check(VersionEntry, withoutNote)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(VersionEntry, { ...valid, timestamp: 12345 })).toBe(false)
  })
})

describe('VersionContent (/api/git/version/:commitId/:space/:category/:slug)', () => {
  const valid = { id: 'a1b2c3d', timestamp: '2026-07-19T12:00:00Z', title: 'Hello World', body: 'Post body text' }
  it('accepts a complete payload', () => {
    expect(Value.Check(VersionContent, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(VersionContent, { ...valid, title: 42 })).toBe(false)
  })
})

describe('RestoreResponse (/api/git/restore)', () => {
  const valid = { restored: true, version_id: 'a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2' }
  it('accepts a complete payload', () => {
    expect(Value.Check(RestoreResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(RestoreResponse, { ...valid, restored: 'true' })).toBe(false)
  })
})

describe('SyncResponse (/api/git/sync)', () => {
  const valid = { success: true, message: 'Synced to remote' }
  it('accepts a complete payload', () => {
    expect(Value.Check(SyncResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SyncResponse, { ...valid, message: 42 })).toBe(false)
  })
})

describe('RemoteDeleteResponse (/api/admin/git-remotes/:codename, DELETE)', () => {
  const valid = { deleted: 'public', spaces_unassigned: 3 }
  it('accepts a complete payload', () => {
    expect(Value.Check(RemoteDeleteResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(RemoteDeleteResponse, { ...valid, spaces_unassigned: '3' })).toBe(false)
  })
})
