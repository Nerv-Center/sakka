/**
 * A post's address: its category and slug. Until the author edits it, a new post's address comes
 * from its title and the server keeps following the title; an address changes only when the
 * Address field or the category was edited.
 */
export type AddressInput = { category: string; slug: string }

/** An approximation of the slug the server derives from a title: lower case, accents dropped, other characters joined by single hyphens. Titles without Latin letters give an empty slug. */
export function titleSlug(title: string): string {
  return title.toLowerCase().normalize('NFKD').replace(/[\u0300-\u036f]/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')
}

/** The applied address with a trimmed slug when its category or slug differs from the one the settings opened with, else `null`. */
export function changedLocation(opened: AddressInput, applied: AddressInput): AddressInput | null {
  const value = { category: applied.category, slug: applied.slug.trim() }
  return value.category === opened.category && value.slug === opened.slug ? null : value
}
