// The icons a list can take, from the admin icon set (Carbon). A list stores
// the bare name; `i-carbon-<name>` is the class that draws it.

/** The 24 icons the picker offers, in the order it shows them. */
export const LIST_ICONS = [
  'tag-group', 'catalog', 'star', 'user', 'events', 'location', 'earth', 'building',
  'tree', 'wheat', 'sun', 'calendar', 'camera', 'image', 'color-palette', 'paint-brush',
  'pen', 'book', 'music', 'game-console', 'face-satisfied', 'favorite', 'bookmark', 'flag',
] as const

export type ListIcon = typeof LIST_ICONS[number]

/** The icon a new list starts with. */
export const DEFAULT_LIST_ICON: ListIcon = 'tag-group'

/**
 * The class that draws a list's icon; a name the picker does not offer draws the default.
 * The classes come from data, so uno.config.ts safelists every one of them.
 */
export function listIconClass(icon: string): string {
  return `i-carbon-${(LIST_ICONS as readonly string[]).includes(icon) ? icon : DEFAULT_LIST_ICON}`
}
