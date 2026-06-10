// External tokenizer for the Typst Lezer grammar.
// Handles constructs that regular tokens cannot:
//   - Heading: only at start of line (SOL-anchored)
//   - BlockComment: spans multiple lines (/* ... */)
//   - RawBlock: spans multiple lines (``` ... ```)
//   - CodeKeyword: word-boundary keyword check so #setting != #set keyword

import { ExternalTokenizer } from '@lezer/lr'
import { Heading, BlockComment, RawBlock, CodeKeyword } from './typst-parser.terms.js'

const NEWLINE   = 10  // '\n'
const SLASH     = 47  // '/'
const STAR      = 42  // '*'
const BACKTICK  = 96  // '`'
const EQUALS    = 61  // '='
const SPACE     = 32  // ' '
const HASH      = 35  // '#'

// Characters that are valid inside a Typst identifier after the first char
function isIdentCont(ch: number): boolean {
  return (ch >= 97 && ch <= 122) ||  // a-z
         (ch >= 65 && ch <= 90)  ||  // A-Z
         (ch >= 48 && ch <= 57)  ||  // 0-9
         ch === 95 ||                 // _
         ch === 45                    // -
}

const KEYWORDS = new Set([
  'set', 'show', 'let', 'import', 'include',
  'if', 'else', 'for', 'while', 'return', 'context',
])

export const typstTokens = new ExternalTokenizer((input) => {
  const atSol = input.pos === 0 || input.peek(-1) === NEWLINE

  // --- Heading (= ... only at start of line) ---
  if (atSol && input.next === EQUALS) {
    while (input.next === EQUALS) input.advance()
    if (input.next !== SPACE) return  // = without space → not a heading
    // Consume rest of line
    while (input.next !== NEWLINE && input.next >= 0) input.advance()
    input.acceptToken(Heading)
    return
  }

  // --- Block comment: /* ... */ (multi-line) ---
  if (input.next === SLASH) {
    input.advance()
    const afterSlash: number = input.next
    if (afterSlash !== STAR) return  // not /*
    input.advance()
    // Use a local to shed the narrowed '47' on input.next throughout this block
    for (;;) {
      const ch: number = input.next
      if (ch < 0) { input.acceptToken(BlockComment); return }
      if (ch === STAR) {
        input.advance()
        const ch2: number = input.next
        if (ch2 === SLASH) {
          input.advance()
          input.acceptToken(BlockComment)
          return
        }
      } else {
        input.advance()
      }
    }
  }

  // --- Raw block: ```[lang]\n...\n``` (multi-line) ---
  if (input.next === BACKTICK) {
    input.advance()
    if (input.next !== BACKTICK) return  // single backtick → RawInline handles it
    input.advance()
    if (input.next !== BACKTICK) return  // double backtick → not a raw block
    input.advance()
    // Count additional backticks for the opening delimiter length
    let delim = 3
    while (input.next === BACKTICK) { delim++; input.advance() }
    // Skip language tag and rest of opening line
    while (input.next !== NEWLINE && input.next >= 0) input.advance()
    // Consume until the matching closing delimiter
    let count = 0
    for (;;) {
      if (input.next < 0) { input.acceptToken(RawBlock); return }
      if (input.next === BACKTICK) {
        count++
        input.advance()
        if (count >= delim) { input.acceptToken(RawBlock); return }
      } else {
        count = 0
        input.advance()
      }
    }
  }

  // --- CodeKeyword: #keyword with word-boundary check ---
  // Only fires when the regular CodeExpr token would also match, ensuring
  // that #setting does NOT match as #set keyword.
  if (input.next === HASH) {
    input.advance()
    // Read the full identifier — read into a local to shed the '35' narrowing
    let cur: number = input.next
    if ((cur < 97 || cur > 122) &&
        (cur < 65  || cur > 90)  &&
        cur !== 95) return  // not a letter or _
    let word = ''
    while (
      (cur >= 97 && cur <= 122) ||
      (cur >= 65 && cur <= 90)  ||
      cur === 95
    ) {
      word += String.fromCharCode(cur)
      input.advance()
      cur = input.next
    }
    // Must end at a non-identifier character (word boundary)
    if (isIdentCont(cur)) return  // continues → not a keyword
    if (KEYWORDS.has(word)) {
      input.acceptToken(CodeKeyword)
    }
    // If not a keyword, return without accepting — CodeExpr handles it
  }
})
