const e = encodeURIComponent

/** URL to the editor for a specific note, with all segments URI-encoded. */
export function noteRoute(space: string, category: string, slug: string): string {
  return `/write/${e(space)}/${e(category)}/${e(slug)}`
}

/** The route that creates the note when it does not exist yet. Any other link to a missing note says it was not found. */
export function newNoteRoute(space: string, category: string, slug: string) {
  return { path: noteRoute(space, category, slug), state: { newNote: true } }
}

/** Whether the current page was opened through `newNoteRoute`, also after a reload. */
export function createsMissingNote(): boolean {
  return (history.state as { newNote?: boolean } | null)?.newNote === true
}

/** The note exists: from now on the current page says that it was not found when it is missing. */
export function forgetMissingNote(): void {
  history.replaceState({ ...history.state, newNote: undefined }, '')
}
