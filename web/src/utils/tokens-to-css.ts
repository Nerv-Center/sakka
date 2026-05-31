// Bridge between the token-backed theme model and the file-based theme editor.
//
// A token theme has no own `static/style.css`; its values come from
// `getThemeTokens()` as `{ values: {path: value}, cssVars: {path: "--varname"} }`.
// The rich FileThemeEditor, however, drives its whole UI off CSS custom
// properties parsed from a stylesheet. `tokensToCss` synthesises that
// stylesheet — a single `:root { … }` block — so the rich editor can edit a
// token theme unchanged. On save, the editor diffs the vars back to token
// overrides instead of writing a file.
//
// Light-mode only: token mode does not yet edit a dark palette, so only the
// `:root` block is emitted (the editor's dark-mode parsing finds nothing).

/**
 * Build a `:root { … }` stylesheet from token values.
 *
 * Emits one `--<varname>: <value>;` declaration per token path that is present
 * in BOTH maps — `values` supplies the value, `cssVars` supplies the custom
 * property name. Paths without a mapped CSS var (e.g. ornament/string tokens
 * the editor has no control for) are skipped.
 */
export function tokensToCss(
  values: Record<string, string>,
  cssVars: Record<string, string>,
): string {
  const lines: string[] = []
  for (const [path, varName] of Object.entries(cssVars)) {
    if (!(path in values)) continue
    // `cssVars` already includes the leading `--`; normalise either form.
    const name = varName.startsWith('--') ? varName : `--${varName}`
    lines.push(`  ${name}: ${values[path]};`)
  }
  return `:root {\n${lines.join('\n')}\n}\n`
}

/**
 * Invert a token `cssVars` map into `varName -> token path`, keyed by the bare
 * variable name (no leading `--`) so it matches the parser's `BaseCssVar.name`.
 * Used on save to map each *changed* CSS var back to the token path to persist.
 */
export function cssVarsToTokenPaths(
  cssVars: Record<string, string>,
): Record<string, string> {
  const out: Record<string, string> = {}
  for (const [path, varName] of Object.entries(cssVars)) {
    const bare = varName.startsWith('--') ? varName.slice(2) : varName
    out[bare] = path
  }
  return out
}
