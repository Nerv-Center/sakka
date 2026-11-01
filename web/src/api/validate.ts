// Runtime response-contract policy for the API client.
//
// Dev builds THROW on a contract mismatch — fail fast while iterating, since
// drift is born in dev. Production builds log once per endpoint and return
// the payload anyway: the realistic production mismatch is a stale
// browser-cached bundle after a server upgrade (or a backend bug), where one
// degraded widget beats a dead page. Build-time gates (typecheck:contracts,
// drift fixtures, CI staleness) remain the primary defense; this is the
// last line.
import { Value } from '@sinclair/typebox/value'
import type { TSchema } from '@sinclair/typebox'

/** Marker: the endpoint has no meaningful body (204, empty, or an ack the
 *  caller ignores). The body is never parsed — also robust to empty 200
 *  bodies, which res.json() rejects. Not an exemption: there is nothing to
 *  validate. */
export const noContent: unique symbol = Symbol('sakka.noContent')
export type NoContent = typeof noContent

/** Marker: response deliberately unvalidated, with the reason attached so
 *  every exemption is greppable and self-justifying in review. Consumers
 *  receive `unknown` and must cast visibly. */
export interface Unvalidated { readonly unvalidatedReason: string }

export function unvalidated(reason: string): Unvalidated {
  return { unvalidatedReason: reason }
}

export function isUnvalidated(x: unknown): x is Unvalidated {
  return typeof x === 'object' && x !== null && 'unvalidatedReason' in x
}

/** Failure-mode seam. `import.meta.env.DEV` is statically false in a
 *  production bundle; vitest runs with dev semantics, so tests flip this to
 *  exercise the prod branch (and restore it afterwards). */
export const contractMode = {
  throwOnMismatch: import.meta.env.DEV,
}

// One log per endpoint per session in prod — an upgrade-skewed cached
// bundle must not spam the console from a polling endpoint. Dev logs every
// time (each call throws anyway).
const loggedEndpoints = new Set<string>()

/** Test-only: reset the prod-log dedupe between cases. */
export function resetContractLogDedupe(): void {
  loggedEndpoints.clear()
}

/** First N validation errors — never spread the full iterator (a large
 *  drifted array yields one error per element). */
function firstErrors(schema: TSchema, json: unknown, n: number): unknown[] {
  const out: unknown[] = []
  for (const error of Value.Errors(schema, json)) {
    out.push(error)
    if (out.length >= n) break
  }
  return out
}

function reportMismatch(schema: TSchema, json: unknown, path: string): void {
  if (!contractMode.throwOnMismatch) {
    const endpoint = path.split('?')[0]!
    if (loggedEndpoints.has(endpoint)) return
    loggedEndpoints.add(endpoint)
  }
  // '[api]' + 'failed validation' are load-bearing: the e2e console
  // assertion and unit tests match on them.
  console.error(
    `[api] ${path} response failed validation — backend shape drift?`,
    firstErrors(schema, json, 5),
  )
}

/** Validate `json` against `schema`. Dev: throw on mismatch. Prod: log
 *  (deduped per endpoint) and continue with the payload. Both paths run
 *  Value.Clean so unknown keys from a buggy/hostile backend never reach
 *  reactive state — including on the prod continue path. */
export function validateResponse<T = unknown>(schema: TSchema, json: unknown, path: string): T {
  if (!Value.Check(schema, json)) {
    reportMismatch(schema, json, path)
    if (contractMode.throwOnMismatch) {
      throw new Error('The server sent a response this page could not read. Reload the page; if it repeats, check the server log.')
    }
  }
  return Value.Clean(schema, json) as T
}
