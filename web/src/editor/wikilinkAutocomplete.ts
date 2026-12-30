import type { CompletionContext, CompletionResult, Completion } from '@codemirror/autocomplete'
import { syntaxTree } from '@codemirror/language'
import type { PostLight } from '@/api/types'
import { rankPosts } from '@/utils/rank-posts'

export interface WikilinkAutocompleteOptions {
  /** Sync slug list snapshot. Caller pre-loads via useSpaceNotesCache.refresh(). */
  getNotes: () => PostLight[]
  /** Optional inline "create new note" flow. Called when the user picks the
   *  "Create new note <query>" row. Should create the note in the current
   *  space and return its slug. Returning null cancels the insertion. */
  onCreateNew?: (query: string) => Promise<{ slug: string } | null>
  /** Skip fenced and indented Markdown code blocks. Defaults to false. */
  syntaxAware?: boolean
}

export function makeWikilinkSource(opts: WikilinkAutocompleteOptions) {
  return (ctx: CompletionContext): CompletionResult | null => {
    // Match `[[...` where ... has no `]` or newline yet.
    const before = ctx.matchBefore(/\[\[[^\]\n]*/)
    if (!before) return null

    if (opts.syntaxAware) {
      // Stay on the typed side of the cursor at the end of a block.
      const cursor = syntaxTree(ctx.state).cursorAt(ctx.pos, -1)
      do {
        if (cursor.name === 'FencedCode' || cursor.name === 'CodeBlock') return null
      } while (cursor.parent())
    }

    const query = before.text.slice(2)  // strip the `[[`
    const notes = opts.getNotes()
    const ranked = rankPosts(notes, query).slice(0, 20)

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

/** @deprecated Use rankPosts from @/utils/rank-posts instead. */
export function rankNotes(notes: PostLight[], q: string): PostLight[] {
  return rankPosts(notes, q)
}
