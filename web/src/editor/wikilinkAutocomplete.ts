import type { CompletionContext, CompletionResult, Completion } from '@codemirror/autocomplete'
import type { PostLight } from '@/api/types'

export interface WikilinkAutocompleteOptions {
  /** Sync slug list snapshot. Caller pre-loads via useSpaceNotesCache.refresh(). */
  getNotes: () => PostLight[]
  /** Optional inline "create new note" flow. Called when the user picks the
   *  "Create new note <query>" row. Should create the note in the current
   *  space and return its slug. Returning null cancels the insertion. */
  onCreateNew?: (query: string) => Promise<{ slug: string } | null>
  /** Optional: when true, skip autocomplete inside code fences / raw blocks.
   *  Phase 3 default: false (we accept all positions; Phase 3.x can layer
   *  syntax-aware filtering later). */
  // TODO: Phase 3.x — inspect the Lezer syntax tree to bail out inside
  // fenced code blocks (`CodeBlock`, `FencedCode` nodes) when syntaxAware=true.
  syntaxAware?: boolean
}

export function makeWikilinkSource(opts: WikilinkAutocompleteOptions) {
  return (ctx: CompletionContext): CompletionResult | null => {
    // Match `[[...` where ... has no `]` or newline yet.
    const before = ctx.matchBefore(/\[\[[^\]\n]*/)
    if (!before) return null

    const query = before.text.slice(2)  // strip the `[[`
    const notes = opts.getNotes()
    const ranked = rankNotes(notes, query).slice(0, 20)

    const options: Completion[] = ranked.map(n => ({
      label: `${n.title} (${n.slug})`,
      detail: n.category_slug,
      type: 'note',
      apply: (view, _completion, from, to) => {
        // Replace the `[[<query>` with `slug]]` (caller passes from/to that
        // covers what's already typed inside the [[).
        view.dispatch({
          changes: { from, to, insert: `${n.slug}]]` },
          selection: { anchor: from + n.slug.length + 2 },
        })
      },
    }))

    const exactMatch = notes.some(n => n.slug === query)
    if (opts.onCreateNew && query.length > 0 && !exactMatch) {
      options.push({
        label: `Create new note "${query}"`,
        type: 'text',
        boost: -99,  // always at the bottom
        apply: async (view, _completion, from, to) => {
          const created = await opts.onCreateNew!(query)
          if (!created) return
          view.dispatch({
            changes: { from, to, insert: `${created.slug}]]` },
            selection: { anchor: from + created.slug.length + 2 },
          })
        },
      })
    }

    return {
      from: before.from + 2,  // start after the `[[`
      options,
      validFor: /^[^\]\n]*$/,
    }
  }
}

export function rankNotes(notes: PostLight[], q: string): PostLight[] {
  if (q === '') return notes  // already ordered by recency
  const needle = q.toLowerCase()
  return notes
    .map(n => ({ n, score: scoreNote(n, needle) }))
    .filter(x => x.score > 0)
    .sort((a, b) => b.score - a.score)
    .map(x => x.n)
}

function scoreNote(n: PostLight, needle: string): number {
  const slug = n.slug.toLowerCase()
  const title = n.title.toLowerCase()
  if (slug.startsWith(needle)) return 3
  if (title.startsWith(needle)) return 2
  if (slug.includes(needle) || title.includes(needle)) return 1
  return 0
}
