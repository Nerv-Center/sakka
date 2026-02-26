import { StreamLanguage, type StreamParser } from '@codemirror/language'
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language'
import { tags } from '@lezer/highlight'

// --- Typst stream parser ---
// Covers the common constructs seen in blog/wiki Typst content.
// Not a full grammar — just enough for useful coloring.

interface TypstState {
  inString: boolean
  inBlockComment: boolean
  inMath: boolean
  inRaw: boolean
  rawDelim: string
}

const typstParser: StreamParser<TypstState> = {
  startState(): TypstState {
    return {
      inString: false,
      inBlockComment: false,
      inMath: false,
      inRaw: false,
      rawDelim: '',
    }
  },

  token(stream, state): string | null {
    // --- Multi-line block comment ---
    if (state.inBlockComment) {
      if (stream.match('*/')) {
        state.inBlockComment = false
        return 'blockComment'
      }
      stream.next()
      return 'blockComment'
    }

    // --- Raw/code block (``` ... ```) ---
    if (state.inRaw) {
      if (stream.match(state.rawDelim)) {
        state.inRaw = false
        state.rawDelim = ''
        return 'string'
      }
      stream.next()
      return 'string'
    }

    // --- String continuation ---
    if (state.inString) {
      while (!stream.eol()) {
        const ch = stream.next()
        if (ch === '\\') {
          stream.next() // skip escaped char
        } else if (ch === '"') {
          state.inString = false
          return 'string'
        }
      }
      return 'string'
    }

    // --- Math mode ($...$) ---
    if (state.inMath) {
      if (stream.eat('$')) {
        state.inMath = false
        return 'atom'
      }
      stream.next()
      return 'atom'
    }

    // --- Start of line: headings (= , ==, ===) ---
    if (stream.sol() && stream.match(/^=+\s/)) {
      stream.skipToEnd()
      return 'heading'
    }

    // --- Line comment (// ...) ---
    if (stream.match('//')) {
      stream.skipToEnd()
      return 'lineComment'
    }

    // --- Block comment start (/* ...) ---
    if (stream.match('/*')) {
      state.inBlockComment = true
      return 'blockComment'
    }

    // --- Raw/code blocks (``` ... ```) ---
    if (stream.match(/^```+/)) {
      const delim = stream.current()
      // Check if it closes on the same line
      const rest = stream.string.slice(stream.pos)
      const closeIdx = rest.indexOf(delim)
      if (closeIdx >= 0) {
        stream.pos += closeIdx + delim.length
        return 'string'
      }
      // Skip optional language tag on opening line
      stream.skipToEnd()
      state.inRaw = true
      state.rawDelim = delim
      return 'string'
    }

    // --- Inline raw (`...`) ---
    if (stream.eat('`')) {
      while (!stream.eol()) {
        if (stream.eat('`')) return 'string'
        stream.next()
      }
      return 'string'
    }

    // --- String literal ---
    if (stream.eat('"')) {
      while (!stream.eol()) {
        const ch = stream.next()
        if (ch === '\\') {
          stream.next()
        } else if (ch === '"') {
          return 'string'
        }
      }
      state.inString = true
      return 'string'
    }

    // --- Math mode ---
    if (stream.eat('$')) {
      // Check for inline close on same position
      if (stream.eat('$')) return 'atom' // empty $$
      state.inMath = true
      return 'atom'
    }

    // --- Labels and references (<label>, @ref) ---
    if (stream.eat('<')) {
      if (stream.match(/^[\w-]+>/)) return 'labelName'
      return null
    }
    if (stream.eat('@')) {
      stream.match(/^[\w-]+/)
      return 'labelName'
    }

    // --- Function calls and keywords (#name) ---
    if (stream.eat('#')) {
      if (stream.match(/^(set|show|let|import|include|if|else|for|while|return|context)\b/)) {
        return 'keyword'
      }
      if (stream.match(/^[\w][\w-]*/)) {
        return 'variableName'
      }
      return null
    }

    // --- Bold (*...*) ---
    if (stream.eat('*')) {
      while (!stream.eol()) {
        if (stream.eat('*')) return 'strong'
        stream.next()
      }
      return 'strong'
    }

    // --- Italic (_..._) ---
    // Only match _ at word boundaries, not inside identifiers
    if (stream.peek() === '_') {
      const before = stream.pos > 0 ? stream.string[stream.pos - 1] : ' '
      if (/[\s\n([]/.test(before) || stream.pos === 0) {
        stream.next()
        while (!stream.eol()) {
          if (stream.eat('_')) return 'emphasis'
          stream.next()
        }
        return 'emphasis'
      }
    }

    // --- Numbers ---
    if (stream.match(/^-?\d+(\.\d+)?(em|pt|mm|cm|in|%)?/)) {
      return 'number'
    }

    // --- List markers (-, +, / at start) ---
    if (stream.sol()) {
      if (stream.match(/^[-+] /)) return 'keyword'
      if (stream.match(/^\/ /)) return 'keyword'
    }

    // Skip anything else
    stream.next()
    return null
  },
}

// --- Highlight style (colors for oneDark-compatible theme) ---
const typstHighlightStyle = HighlightStyle.define([
  { tag: tags.heading, color: '#e5c07b', fontWeight: 'bold' },
  { tag: tags.keyword, color: '#c678dd' },
  { tag: tags.variableName, color: '#61afef' },
  { tag: tags.string, color: '#98c379' },
  { tag: tags.lineComment, color: '#5c6370', fontStyle: 'italic' },
  { tag: tags.blockComment, color: '#5c6370', fontStyle: 'italic' },
  { tag: tags.atom, color: '#d19a66' },        // math
  { tag: tags.number, color: '#d19a66' },
  { tag: tags.strong, fontWeight: 'bold' },
  { tag: tags.emphasis, fontStyle: 'italic' },
  { tag: tags.labelName, color: '#56b6c2' },   // labels & refs
])

export function typstLanguage() {
  return [
    StreamLanguage.define(typstParser),
    syntaxHighlighting(typstHighlightStyle),
  ]
}
