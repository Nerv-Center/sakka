// web/src/api/schemas.ts
//
// Runtime validation for the highest-risk API responses. The TypeScript
// interfaces in ./types.ts are a COMPILE-TIME contract that the running backend
// can silently drift from: a renamed, removed, or retyped field still compiles
// and then renders blank (e.g. /api/auth/me missing `username`/`role`, or the
// PostLight.tags class). These zod schemas re-assert the shape at the fetch
// boundary so drift fails loudly — a logged error + a thrown/nulled result —
// instead of painting an empty UI.
//
// Keep each schema in sync with its interface in ./types.ts. zod strips unknown
// keys by default, so DECLARE every field the frontend reads: an additive
// backend field passes (and is dropped), while a missing or retyped required
// field fails. Validation is opt-in per endpoint (pass the schema to request(),
// or call .safeParse() where a function uses raw fetch) — expand coverage
// incrementally; today only the two below are wired.

import { z } from 'zod'

/** Mirrors UserInfo in ./types.ts — the /api/auth/me payload. */
export const UserInfoSchema = z.object({
  id: z.number(),
  username: z.string(),
  role: z.string(),
  display_name: z.string().nullable(),
  default_bundle: z.string().nullable(),
  public_contributions: z.boolean(),
})

/** Mirrors PostLight in ./types.ts — the [[ autocomplete / navigator cache. */
export const PostLightSchema = z.object({
  slug: z.string(),
  title: z.string(),
  category_slug: z.string(),
  updated_at: z.number(),
  tags: z.array(z.string()),
  parent_category: z.string().nullable(),
  parent_slug: z.string().nullable(),
})

/** Mirrors InviteRedeemer in ./types.ts. */
export const InviteRedeemerSchema = z.object({
  user_id: z.number(),
  username: z.string(),
  redeemed_at: z.number(),
})

/** Mirrors InvitationEntry in ./types.ts — the invitation list rows.
 *  Wire into listSpaceInvitations and the instance list to catch backend drift
 *  on the new redeemers field and any future field additions. */
export const InvitationEntrySchema = z.object({
  token_hash: z.string(),
  email: z.string().nullable(),
  role: z.string(),
  invited_by: z.number().nullable(),
  created_at: z.number(),
  expires_at: z.number(),
  used_at: z.number().nullable(),
  identity_type: z.string().nullable(),
  identity_value: z.string().nullable(),
  scope_type: z.string(),
  scope_value: z.string().nullable(),
  max_uses: z.number(),
  use_count: z.number(),
  theme: z.string().nullable(),
  message: z.string().nullable(),
  redeemers: z.array(InviteRedeemerSchema).optional(),
})

/** Mirrors InvitationListResponse + StatusCounts in ./types.ts.
 *  Validates the envelope returned by both listInvitations and
 *  listSpaceInvitations so backend drift on any field (including redeemers)
 *  fails loudly at the fetch boundary instead of rendering a blank UI. */
export const InvitationListResponseSchema = z.object({
  invitations: z.array(InvitationEntrySchema),
  counts: z.object({
    active: z.number(),
    used: z.number(),
    expired: z.number(),
  }),
})
