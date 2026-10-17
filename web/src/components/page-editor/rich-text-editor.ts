import StarterKit from '@tiptap/starter-kit'
import { TableKit } from '@tiptap/extension-table'
import { safeRichTextLink } from './rich-text'

/** Loaded with the modal, never with the page list or section inspector. */
export function richTextExtensions() {
  return [StarterKit.configure({
    heading: { levels: [2, 3, 4] },
    trailingNode: false,
    link: { openOnClick: false, autolink: false, linkOnPaste: false, isAllowedUri: safeRichTextLink, HTMLAttributes: { target: null, rel: null, class: null } },
  }), TableKit.configure({ table: { resizable: false } })]
}
