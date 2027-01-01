// Drift tests for the pages/remixes/library/bundles/packages/build/preview/baitai
// domain's GENERATED API contracts. Same pattern as drift.test.ts: these assert
// the failure modes a hand-written validation layer would have caught (missing
// field, retyped field, additive forward-compat) - now against the schemas
// generated from the Rust structs.
//
// Note: plain Option<T> fields are optional in the generated contract, so
// missing-field rejection is only asserted for genuinely-required fields.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  Page, PageSummary, PageTemplate, CreatePageResponse,
  Remix, RemixUsage,
  LibModule, LibModuleContent,
  BundleInfo, FrozenResponse,
  PackageListResponse,
  BuildOperation, PreviewResult, StorePreviewResponse,
  BaitaiJobsResponse, RetryResponse, CancelResponse,
} from './index'

// ── Complex/nested types — full quartets ────────────────────────────────

describe('Page (/api/admin/pages/:slug — PageFull)', () => {
  const valid = {
    id: 1, slug: 'about', title: 'About Us', mode: 'block', layout: 'default',
    in_nav: true, nav_order: 0, template: 'blank-block',
    created_at: 1700000000, updated_at: 1700000000, body: '[]',
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(Page, valid)).toBe(true)
  })
  it('accepts template as null or omitted (pages created outside a template)', () => {
    expect(Value.Check(Page, { ...valid, template: null })).toBe(true)
    const { template: _t, ...withoutTemplate } = valid
    expect(Value.Check(Page, withoutTemplate)).toBe(true)
  })
  it('accepts mode/layout values beyond the current 2-value vocabulary (open string, not a closed set)', () => {
    expect(Value.Check(Page, { ...valid, mode: 'future-mode', layout: 'future-layout' })).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { title: _t, ...drifted } = valid
    expect(Value.Check(Page, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(Page, { ...valid, in_nav: 'true' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(Page, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('Remix (/api/admin/remixes/:id)', () => {
  const valid = {
    id: 1, filename: 'photo.jpg', label: 'face crop',
    transforms: '{"focal":"30% 20%"}', created_at: 1700000000, updated_at: 1700000000,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(Remix, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { label: _l, ...drifted } = valid
    expect(Value.Check(Remix, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(Remix, { ...valid, id: '1' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(Remix, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('PackageListResponse (/api/packages)', () => {
  const validPackage = {
    name: 'note-me', version: '0.6.0', entrypoint: 'lib.typ',
    description: 'GitHub-style admonitions', authors: ['forem'], license: 'MIT',
    installed: true,
  }
  const valid = { packages: [validPackage], total: 1, page: 1, per_page: 24, categories: ['utility'] }
  it('accepts a complete payload', () => {
    expect(Value.Check(PackageListResponse, valid)).toBe(true)
  })
  it('accepts a package with categories/keywords/repository/updated_at/compiler omitted or null', () => {
    expect(Value.Check(PackageListResponse, valid)).toBe(true)
    const withOptional = {
      ...validPackage, categories: ['tag'], keywords: ['keyword'],
      repository: null, updated_at: null, compiler: null,
    }
    expect(Value.Check(PackageListResponse, { ...valid, packages: [withOptional] })).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { total: _t, ...drifted } = valid
    expect(Value.Check(PackageListResponse, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PackageListResponse, { ...valid, total: '1' })).toBe(false)
  })
  it('rejects a retyped nested package field', () => {
    const badPackage = { ...validPackage, installed: 'true' }
    expect(Value.Check(PackageListResponse, { ...valid, packages: [badPackage] })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(PackageListResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('PreviewResult (/api/preview)', () => {
  const valid = { html: '<p>Hello</p>', media_bases: ['/media'] }
  it('accepts a complete payload', () => {
    expect(Value.Check(PreviewResult, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    expect(Value.Check(PreviewResult, {})).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PreviewResult, { html: 42 })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(PreviewResult, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('BaitaiJobsResponse (/api/admin/baitai/jobs)', () => {
  const validJob = {
    id: 1, media_filename: 'blog/photo.png', space: 'blog', backend: 'local',
    kind: 'avif', status: 'pending', progress: 0, attempts: 0,
    last_error: null, created_at: 1700000000, completed_at: null, claimed_at: null,
    params: null, output_path: null, error_log: null, source_specs: null,
  }
  const valid = { jobs: [validJob], encoder_online: true }

  it('accepts a complete payload', () => {
    expect(Value.Check(BaitaiJobsResponse, valid)).toBe(true)
  })
  it('accepts every Option field on a job as omitted (not just null)', () => {
    const {
      space: _s, last_error: _le, completed_at: _ca, claimed_at: _cla,
      params: _p, output_path: _op, error_log: _el, source_specs: _ss,
      ...minimalJob
    } = validJob
    expect(Value.Check(BaitaiJobsResponse, { jobs: [minimalJob], encoder_online: false })).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { status: _st, ...drifted } = validJob
    expect(Value.Check(BaitaiJobsResponse, { jobs: [drifted], encoder_online: true })).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(BaitaiJobsResponse, { ...valid, encoder_online: 'true' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(BaitaiJobsResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })

  // status: sakka_db::baitai_jobs is the sole writer of the column, and every
  // write site sets one of five literals — the closed contract has teeth.
  it('rejects a status value outside the five known lifecycle states', () => {
    const bogusJob = { ...validJob, status: 'bogus' }
    expect(Value.Check(BaitaiJobsResponse, { jobs: [bogusJob], encoder_online: true })).toBe(false)
  })
  // kind: the opposite of status — a corrupted/unrecognised kind is an
  // anticipated case in the backend (next_job's own defense), not a value
  // every write site controls, so the contract stays an open string.
  it('accepts a kind value outside the four known encode kinds (open string, unlike status)', () => {
    const futureKind = { ...validJob, kind: 'future-codec' }
    expect(Value.Check(BaitaiJobsResponse, { jobs: [futureKind], encoder_online: true })).toBe(true)
  })

  it('accepts a populated error_log entry and rejects a retyped one', () => {
    const errorLog = [{
      attempt: 1, at: 1700000000, stage: 'transcode', exit_code: 1,
      summary: 'ffmpeg failed', log: 'stderr tail',
    }]
    expect(Value.Check(BaitaiJobsResponse, { jobs: [{ ...validJob, error_log: errorLog }], encoder_online: true })).toBe(true)
    // exit_code is Option<i64> — omitted/null must both validate.
    const { exit_code: _ec, ...entryWithoutExitCode } = errorLog[0]!
    expect(Value.Check(BaitaiJobsResponse, { jobs: [{ ...validJob, error_log: [entryWithoutExitCode] }], encoder_online: true })).toBe(true)
    const badLog = [{ ...errorLog[0]!, exit_code: 'one' }]
    expect(Value.Check(BaitaiJobsResponse, { jobs: [{ ...validJob, error_log: badLog }], encoder_online: true })).toBe(false)
  })

  it('accepts a populated source_specs and rejects a retyped field', () => {
    const specs = { codec: 'h264', width: 1920, height: 1080, fps: 29.97, duration_secs: 123.0 }
    expect(Value.Check(BaitaiJobsResponse, { jobs: [{ ...validJob, kind: 'video', source_specs: specs }], encoder_online: true })).toBe(true)
    const badSpecs = { ...specs, width: '1920' }
    expect(Value.Check(BaitaiJobsResponse, { jobs: [{ ...validJob, kind: 'video', source_specs: badSpecs }], encoder_online: true })).toBe(false)
  })
})

// ── Flat trivial responses — slim pairs ─────────────────────────────────

describe('PageSummary (/api/admin/pages)', () => {
  const valid = {
    id: 1, slug: 'about', title: 'About', mode: 'block', layout: 'default',
    in_nav: false, nav_order: 0, template: null, created_at: 1700000000, updated_at: 1700000000,
  }
  it('accepts a complete payload, and template as null or omitted', () => {
    expect(Value.Check(PageSummary, valid)).toBe(true)
    const { template: _t, ...withoutTemplate } = valid
    expect(Value.Check(PageSummary, withoutTemplate)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PageSummary, { ...valid, nav_order: '0' })).toBe(false)
  })
})

describe('PageTemplate (/api/admin/pages/templates)', () => {
  const valid = { id: 'blank-block', name: 'Blank (block mode)', mode: 'block', layout: 'default' }
  it('accepts a complete payload', () => {
    expect(Value.Check(PageTemplate, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PageTemplate, { ...valid, mode: 42 })).toBe(false)
  })
})

describe('CreatePageResponse (/api/admin/pages, POST)', () => {
  const valid = { id: 1, slug: 'about' }
  it('accepts a complete payload', () => {
    expect(Value.Check(CreatePageResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(CreatePageResponse, { ...valid, id: '1' })).toBe(false)
  })
})

describe('RemixUsage (/api/admin/remixes/:id/usage)', () => {
  const valid = { spaces: ['blog', 'notes'] }
  it('accepts a complete payload', () => {
    expect(Value.Check(RemixUsage, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(RemixUsage, { spaces: 'blog' })).toBe(false)
  })
})

describe('LibModule (/api/lib)', () => {
  const valid = { name: 'helpers', filename: 'helpers.typ', exports: ['note', 'tip'] }
  it('accepts a complete payload', () => {
    expect(Value.Check(LibModule, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(LibModule, { ...valid, exports: 'note' })).toBe(false)
  })
})

describe('LibModuleContent (/api/lib/:name)', () => {
  const valid = { name: 'helpers', filename: 'helpers.typ', content: '#let note(body) = body', exports: ['note'] }
  it('accepts a complete payload', () => {
    expect(Value.Check(LibModuleContent, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(LibModuleContent, { ...valid, content: 42 })).toBe(false)
  })
})

describe('BundleInfo (/api/bundles)', () => {
  const valid = {
    slug: 'note-me', name: 'Note Me', description: 'GitHub-style admonitions',
    package: 'note-me', version: '0.6.0', template: '#import "@preview/note-me:0.6.0": *',
    installed: true, installed_version: '0.6.0', update_available: false, frozen: false,
  }
  it('accepts a complete payload, and installed_version as null or omitted (not installed)', () => {
    expect(Value.Check(BundleInfo, valid)).toBe(true)
    expect(Value.Check(BundleInfo, { ...valid, installed_version: null })).toBe(true)
    const { installed_version: _iv, ...withoutVersion } = valid
    expect(Value.Check(BundleInfo, withoutVersion)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(BundleInfo, { ...valid, installed: 'true' })).toBe(false)
  })
})

describe('FrozenResponse (/api/bundles/:slug/freeze)', () => {
  const valid = { frozen: true }
  it('accepts a complete payload', () => {
    expect(Value.Check(FrozenResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(FrozenResponse, { frozen: 'true' })).toBe(false)
  })
})

describe('BuildOperation (/api/build)', () => {
  const valid = { id: 'build-id', status: 'succeeded', result: { theme_exclusions: [{ theme: 'ghost', reason: "space.kernel: theme 'ghost' not found" }], invalid_publish_times: [{ post: 'blog/misc/notes', publish_at: '2099-06-01 09:00' }], invalid_addresses: [{ address: 'blog/misc/launch-notes', reason: 'slug must be at most 96 characters' }], links_to_left_out: ['blog/misc/launch-notes'], links_to_private_spaces: [{ document: 'header menu of news', label: 'Old notes' }] }, error: null }
  it('accepts a complete payload, including an empty theme_exclusions array', () => {
    expect(Value.Check(BuildOperation, valid)).toBe(true)
    expect(Value.Check(BuildOperation, { id: 'build-id', status: 'queued', result: null, error: null })).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(BuildOperation, { ...valid, status: 42 })).toBe(false)
  })
})

describe('StorePreviewResponse (/api/preview/html)', () => {
  const valid = { token: 'abc123' }
  it('accepts a complete payload', () => {
    expect(Value.Check(StorePreviewResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(StorePreviewResponse, { token: 42 })).toBe(false)
  })
})

describe('RetryResponse (/api/admin/baitai/jobs/:id/retry)', () => {
  const valid = { retried: true }
  it('accepts a complete payload', () => {
    expect(Value.Check(RetryResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(RetryResponse, { retried: 'true' })).toBe(false)
  })
})

describe('CancelResponse (/api/admin/baitai/jobs/:id/cancel)', () => {
  const valid = { canceled: true }
  it('accepts a complete payload', () => {
    expect(Value.Check(CancelResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(CancelResponse, { canceled: 'true' })).toBe(false)
  })
})
