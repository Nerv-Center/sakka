/**
 * Count words in Typst source text.
 *
 * The previous implementation (`trim().split(/\s+/).filter(Boolean).length`)
 * counted any whitespace-separated token as a word — including Typst
 * markup like `==`, list bullets `-`, function calls `#strike[...]`,
 * and code blocks. That's misleading for an editor that surfaces the
 * count on the manuscript head.
 *
 * This counter strips structural Typst syntax before tokenizing and
 * only counts tokens that contain at least one Unicode letter or digit.
 */
export function countWords(text: string): number {
  if (!text) return 0

  let stripped = text

  // Fenced code blocks (``` ... ```) — drop entirely
  stripped = stripped.replace(/```[\s\S]*?```/g, ' ')

  // Math expressions ($ ... $) — drop entirely (typst inline math)
  stripped = stripped.replace(/\$[^$\n]*\$/g, ' ')

  // Inline code (` ... `)
  stripped = stripped.replace(/`[^`\n]*`/g, ' ')

  // Import statements (#import "sakka.typ": media) — drop entirely, with a
  // parenthesised name list that spans lines
  stripped = stripped.replace(/#import\b[^\n(]*(?:\([^)]*\))?[^\n]*/g, ' ')

  // Typst function calls: #func[content], #func(args)[content], #func(args)
  // Match the function name and its immediately-following [..] / (..) blocks.
  // We keep the content of [..] (it's prose) but drop the # marker and args.
  stripped = stripped.replace(/#[a-zA-Z][a-zA-Z0-9_-]*(?:\([^)]*\))?/g, ' ')

  // URLs
  stripped = stripped.replace(/https?:\/\/\S+/g, ' ')

  // Line-leading structural markers: heading (= == ===), list (- + *), HR
  // Only at the start of a line, followed by whitespace.
  stripped = stripped.replace(/^\s*[=\-+*]+\s+/gm, ' ')

  // Tokenize: a "word" must start with a Unicode letter or digit and may
  // contain internal letters/digits, apostrophes (don't), hyphens
  // (state-of-the-art counts as one), and underscores.
  const matches = stripped.match(/[\p{L}\p{N}][\p{L}\p{N}'\-_]*/gu)
  return matches ? matches.length : 0
}
