import { isiOS, isMacOS } from '@tiptap/core'

/** The platform's Mod key as the editor's own `Mod-` shortcuts read it: Cmd on Apple systems, Ctrl elsewhere. */
export function modKey(event: KeyboardEvent): boolean {
  return isMacOS() || isiOS() ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey
}
