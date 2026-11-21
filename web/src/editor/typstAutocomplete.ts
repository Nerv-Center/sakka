import { autocompletion, CompletionContext, type Completion } from '@codemirror/autocomplete'

// --- Sakka helpers (from sakka.typ) ---
const sakkaHelpers: Completion[] = [
  {
    label: 'media',
    type: 'function',
    detail: 'Sakka helper',
    info: 'media(src, alt: "", caption: none, width: "100%")',
    apply: '#media("filename")',
  },
  {
    label: 'youtube',
    type: 'function',
    detail: 'Sakka helper',
    info: 'youtube(url-or-id, width: "560", height: "315")',
    apply: '#youtube("")',
  },
  {
    label: 'accordion',
    type: 'function',
    detail: 'Sakka helper',
    info: 'accordion(title, open: false)[body]',
    apply: '#accordion("")[]\n',
  },
  {
    label: 'sort-table',
    type: 'function',
    detail: 'Sakka helper',
    info: 'sort-table(headers: (), footer: none, rows)',
    apply: '#sort-table(\n  headers: ([Col 1], [Col 2]),\n  (\n    ([Data], [Data]),\n  ),\n)\n',
  },
]

// --- Typst built-in functions ---
const typstFunctions: Completion[] = [
  // Document & layout
  { label: 'set', type: 'keyword', detail: 'set rule' },
  { label: 'show', type: 'keyword', detail: 'show rule' },
  { label: 'let', type: 'keyword', detail: 'variable binding' },
  { label: 'import', type: 'keyword', detail: 'import module', apply: '#import "": ' },
  { label: 'include', type: 'keyword', detail: 'include file', apply: '#include ""' },
  { label: 'if', type: 'keyword', detail: 'conditional' },
  { label: 'else', type: 'keyword', detail: 'else branch' },
  { label: 'for', type: 'keyword', detail: 'for loop' },
  { label: 'while', type: 'keyword', detail: 'while loop' },
  { label: 'return', type: 'keyword', detail: 'return value' },
  { label: 'context', type: 'keyword', detail: 'context expression' },

  // Text & markup
  { label: 'text', type: 'function', detail: 'text element' },
  { label: 'heading', type: 'function', detail: 'heading element' },
  { label: 'strong', type: 'function', detail: 'bold text' },
  { label: 'emph', type: 'function', detail: 'italic text' },
  { label: 'underline', type: 'function', detail: 'underlined text' },
  { label: 'strike', type: 'function', detail: 'strikethrough' },
  { label: 'highlight', type: 'function', detail: 'highlighted text' },
  { label: 'super', type: 'function', detail: 'superscript' },
  { label: 'sub', type: 'function', detail: 'subscript' },
  { label: 'raw', type: 'function', detail: 'raw/code block' },
  { label: 'link', type: 'function', detail: 'hyperlink', apply: '#link("")[text]' },
  { label: 'footnote', type: 'function', detail: 'footnote' },
  { label: 'cite', type: 'function', detail: 'citation' },
  { label: 'bibliography', type: 'function', detail: 'bibliography' },
  { label: 'outline', type: 'function', detail: 'table of contents' },

  // Lists
  { label: 'list', type: 'function', detail: 'bullet list' },
  { label: 'enum', type: 'function', detail: 'numbered list' },
  { label: 'terms', type: 'function', detail: 'term list' },

  // Layout
  { label: 'page', type: 'function', detail: 'page settings' },
  { label: 'pagebreak', type: 'function', detail: 'page break' },
  { label: 'par', type: 'function', detail: 'paragraph' },
  { label: 'parbreak', type: 'function', detail: 'paragraph break' },
  { label: 'linebreak', type: 'function', detail: 'line break' },
  { label: 'v', type: 'function', detail: 'vertical space' },
  { label: 'h', type: 'function', detail: 'horizontal space' },
  { label: 'block', type: 'function', detail: 'block element' },
  { label: 'box', type: 'function', detail: 'inline box' },
  { label: 'grid', type: 'function', detail: 'grid layout' },
  { label: 'stack', type: 'function', detail: 'stack layout' },
  { label: 'columns', type: 'function', detail: 'column layout' },
  { label: 'colbreak', type: 'function', detail: 'column break' },
  { label: 'align', type: 'function', detail: 'alignment' },
  { label: 'pad', type: 'function', detail: 'padding' },
  { label: 'place', type: 'function', detail: 'absolute placement' },
  { label: 'move', type: 'function', detail: 'offset element' },
  { label: 'rotate', type: 'function', detail: 'rotate element' },
  { label: 'scale', type: 'function', detail: 'scale element' },
  { label: 'hide', type: 'function', detail: 'hidden element' },
  { label: 'repeat', type: 'function', detail: 'repeat content' },

  // Tables & figures
  { label: 'table', type: 'function', detail: 'native table' },
  { label: 'figure', type: 'function', detail: 'figure with caption' },
  { label: 'image', type: 'function', detail: 'local image', apply: '#image("")' },

  // Drawing
  { label: 'line', type: 'function', detail: 'draw line' },
  { label: 'rect', type: 'function', detail: 'rectangle' },
  { label: 'circle', type: 'function', detail: 'circle' },
  { label: 'ellipse', type: 'function', detail: 'ellipse' },
  { label: 'polygon', type: 'function', detail: 'polygon' },
  { label: 'path', type: 'function', detail: 'path' },

  // State & introspection
  { label: 'counter', type: 'function', detail: 'counter' },
  { label: 'state', type: 'function', detail: 'mutable state' },
  { label: 'query', type: 'function', detail: 'query elements' },
  { label: 'selector', type: 'function', detail: 'element selector' },
  { label: 'numbering', type: 'function', detail: 'numbering pattern' },
  { label: 'regex', type: 'function', detail: 'regular expression' },

  // Data
  { label: 'json', type: 'function', detail: 'load JSON' },
  { label: 'csv', type: 'function', detail: 'load CSV' },
  { label: 'toml', type: 'function', detail: 'load TOML' },
  { label: 'yaml', type: 'function', detail: 'load YAML' },
  { label: 'xml', type: 'function', detail: 'load XML' },
  { label: 'read', type: 'function', detail: 'read file' },

  // HTML (Typst 0.12+)
  { label: 'html.elem', type: 'function', detail: 'HTML element' },
]

// --- Dynamic library completions (set at runtime by useCodemirror) ---
let libCompletions: Completion[] = []
let libModuleNames: string[] = []

/** Update library completions from fetched module data. */
export function setLibCompletions(modules: { filename: string; exports: string[] }[]) {
  libModuleNames = modules.map(m => m.filename)
  libCompletions = modules.flatMap(m =>
    m.exports.map(exp => ({
      label: exp,
      type: 'function' as const,
      detail: `from ${m.filename}`,
      apply: `#${exp}`,
    })),
  )
}

// --- Sakka parameter value completions ---
// Maps function names to their parameters and known valid values.
// This fills the gap where tinymist only knows default values.
const sakkaParamValues: Record<string, Record<string, { values: string[]; detail?: string }>> = {
  spoiler: {
    style: {
      values: ['blur', 'mosaic', 'censored', 'block', 'redacted'],
      detail: 'spoiler style',
    },
  },
  media: {
    fit: {
      values: ['cover', 'contain', 'stretch', 'pixelated'],
      detail: 'object-fit',
    },
    scaling: {
      values: ['pixelated'],
      detail: 'image-rendering',
    },
  },
  carousel: {
    fit: {
      values: ['cover', 'contain', 'stretch'],
      detail: 'slide fit',
    },
  },
}

const staticCompletions = [...sakkaHelpers, ...typstFunctions]

function typstCompletionSource(context: CompletionContext) {
  // Match after `#` — the trigger character for Typst functions
  const match = context.matchBefore(/#[\w-]*/)
  if (!match) return null

  const allCompletions = [...staticCompletions, ...libCompletions]

  return {
    from: match.from,
    options: allCompletions.map(c => ({
      ...c,
      // If the completion has a custom apply string, use it as-is
      // Otherwise, prepend # to the label
      apply: c.apply ?? `#${c.label}`,
    })),
    filter: true, // let CM6 fuzzy-filter based on query
  }
}

/**
 * Match a sakka function param context from text before the cursor.
 * Returns { funcName, paramName, partial } or null.
 * Exported for testing.
 */
export function matchParamContext(textBefore: string): { funcName: string; paramName: string; partial: string } | null {
  const m = textBefore.match(/#([\w-]+)\(.*?(\w+)\s*:\s*"([^"]*)$/)
  if (!m) return null
  return { funcName: m[1]!, paramName: m[2]!, partial: m[3]! }
}

/**
 * Look up valid values for a sakka function parameter.
 * Returns the values array or null if not a known param.
 * Exported for testing.
 */
export function lookupParamValues(funcName: string, paramName: string): string[] | null {
  return sakkaParamValues[funcName]?.[paramName]?.values ?? null
}

/**
 * Completes parameter values inside sakka function calls.
 * Detects patterns like `#spoiler(style: "` and offers valid values.
 * Also handles replacing existing values correctly (no double-quote mess).
 */
function sakkaParamValueSource(context: CompletionContext) {
  const line = context.state.doc.lineAt(context.pos)
  const textBefore = line.text.slice(0, context.pos - line.from)

  const match = matchParamContext(textBefore)
  if (!match) return null

  const { funcName, paramName, partial } = match
  const values = lookupParamValues(funcName, paramName)
  if (!values) return null

  const paramDef = sakkaParamValues[funcName]?.[paramName]

  // Calculate replacement range: from the opening quote to the closing quote
  // (or end of partial if no closing quote yet)
  const quoteStart = context.pos - partial.length
  const textAfter = line.text.slice(context.pos - line.from)
  const closingQuote = textAfter.indexOf('"')
  const replaceTo = closingQuote >= 0 ? context.pos + closingQuote : context.pos

  return {
    from: quoteStart,
    to: replaceTo,
    options: values.map(v => ({
      label: v,
      type: 'enum' as const,
      detail: paramDef?.detail,
    })),
    filter: true,
  }
}

function importPathCompletionSource(context: CompletionContext) {
  // Match after `#import "` — suggest module filenames
  const match = context.matchBefore(/#import\s+"[\w.-]*/)
  if (!match) return null

  const quoteIdx = match.text.lastIndexOf('"')
  if (quoteIdx === -1) return null

  const allFiles = ['sakka.typ', ...libModuleNames]

  return {
    from: match.from + quoteIdx + 1,
    options: allFiles.map(name => ({
      label: name,
      type: 'file' as const,
      detail: 'module',
    })),
    filter: true,
  }
}

/** Build the autocompletion extension for non-LSP mode. `extraSources` are
 *  prepended to the override list so they get first chance at matching
 *  (e.g. the `[[` wikilink source in notes mode). They must return `null`
 *  when they don't apply so the typst sources can run. */
export function typstAutocomplete(extraSources: import('@codemirror/autocomplete').CompletionSource[] = []) {
  return autocompletion({
    override: [...extraSources, sakkaParamValueSource, importPathCompletionSource, typstCompletionSource],
    activateOnTyping: true,
    icons: true,
  })
}

/** Standalone param-value completion source for use alongside the LSP. */
export { sakkaParamValueSource }
