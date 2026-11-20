import { diffLines } from './line-diff'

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
  return words(text).length
}

/** The words of Typst source text, in order, as `countWords` counts them. */
export function words(text: string): string[] {
  if (!text) return []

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
  return stripped.match(/[\p{L}\p{N}][\p{L}\p{N}'\-_]*/gu) ?? []
}

/** A comparison that takes longer than this returns a coarser count, so a large rewrite is counted quickly. */
const COMPARISON_TIME_LIMIT_MS = 250

/**
 * How many words `after` adds to `before` and removes from it. Each word is compared as one line, so line breaks
 * and spacing are not changes. A comparison that hits its time limit counts a coarser, larger change.
 */
export function changedWords(before: string, after: string): { added: number; removed: number } {
  const { lines } = diffLines(words(before).join('\n'), words(after).join('\n'), { timeoutMs: COMPARISON_TIME_LIMIT_MS })
  return { added: lines.filter(line => line.kind === 'added').length, removed: lines.filter(line => line.kind === 'removed').length }
}
