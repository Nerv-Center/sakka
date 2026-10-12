export type InsertionGroup = 'format' | 'structure' | 'insert' | 'more'

export interface Insertion {
  id: string
  label: string                 // i18n key fragment (resolved at use site)
  icon: string                  // unocss class
  group: InsertionGroup
  /** If true, only inserts at line start (e.g. headings). */
  atLineStart?: boolean
  /** For wrap-style: the wrapper character(s) (e.g. "*"). */
  wrapper?: string
  /** For prefix-style: the text to prepend (e.g. "= " for H1). */
  prefix?: string
  /** For snippet-style: full snippet inserted at cursor with $0 marking final cursor. */
  snippet?: string
}

export function wrapSelection(text: string, wrapper: string): string {
  return `${wrapper}${text}${wrapper}`
}

export const TYPST_INSERTIONS: Insertion[] = [
  // Format
  { id: 'bold',   label: 'bold',   icon: 'i-carbon-text-bold',          group: 'format', wrapper: '*' },
  { id: 'italic', label: 'italic', icon: 'i-carbon-text-italic',        group: 'format', wrapper: '_' },
  { id: 'strike', label: 'strike', icon: 'i-carbon-text-strikethrough', group: 'format', snippet: '#strike[$0]' },
  { id: 'code',   label: 'code',   icon: 'i-carbon-code',               group: 'format', wrapper: '`' },
  { id: 'link',   label: 'link',   icon: 'i-carbon-link',               group: 'format', snippet: '#link("$0")[]' },

  // Structure
  { id: 'h1',    label: 'h1',       icon: 'i-sakka-heading-1',       group: 'structure', atLineStart: true, prefix: '= ' },
  { id: 'h2',    label: 'h2',       icon: 'i-sakka-heading-2',       group: 'structure', atLineStart: true, prefix: '== ' },
  { id: 'h3',    label: 'h3',       icon: 'i-sakka-heading-3',       group: 'structure', atLineStart: true, prefix: '=== ' },
  { id: 'ul',    label: 'list',     icon: 'i-carbon-list',           group: 'structure', atLineStart: true, prefix: '- ' },
  { id: 'ol',    label: 'numberedList', icon: 'i-carbon-list-numbered',  group: 'structure', atLineStart: true, prefix: '+ ' },
  { id: 'quote', label: 'quote',    icon: 'i-carbon-quotes',         group: 'structure', snippet: '#quote[$0]' },
  { id: 'hr',    label: 'hr',       icon: 'i-carbon-subtract',       group: 'structure', atLineStart: true, snippet: '#line(length: 100%)\n' },

  // Insert
  { id: 'media',     label: 'media',     icon: 'i-carbon-image',        group: 'insert', snippet: '#media("$0")' },
  { id: 'youtube',   label: 'youtube',   icon: 'i-carbon-video-player', group: 'insert', snippet: '#youtube("$0")' },
  { id: 'accordion', label: 'accordion', icon: 'i-carbon-row-expand',   group: 'insert', snippet: '#accordion("$0", [\n  \n])' },
  { id: 'callout',   label: 'callout',   icon: 'i-carbon-chat',         group: 'insert', snippet: '#callout[$0]' },
  { id: 'codeblock', label: 'codeblock', icon: 'i-carbon-code-block',   group: 'insert', snippet: '```$0\n\n```' },
  { id: 'math',      label: 'math',      icon: 'i-carbon-function',     group: 'insert', snippet: '$ $0 $' },

  // More
  { id: 'carousel',  label: 'carousel',  icon: 'i-carbon-carousel-horizontal', group: 'more', snippet: '#carousel(\n  media("$0"),\n  media(""),\n)\n' },
  { id: 'compare',   label: 'compare',   icon: 'i-carbon-compare',             group: 'more', snippet: '#compare("$0", "")' },
  { id: 'sorttable', label: 'sortTable', icon: 'i-carbon-table',               group: 'more', snippet: '#sort-table(\n  columns: ($0,),\n  rows: (),\n)\n' },
]
