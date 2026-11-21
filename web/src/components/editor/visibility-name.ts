/** The post page's message key for each visibility a post can have. */
const keys = { public: 'settings.public', unlisted: 'settings.unlisted', private: 'settings.private' } as const
export type VisibilityKey = typeof keys[keyof typeof keys]

/** The message key for `value`; undefined for a value the page does not know, which then shows as stored. */
export function visibilityKey(value: string): VisibilityKey | undefined {
  return Object.hasOwn(keys, value) ? keys[value as keyof typeof keys] : undefined
}
