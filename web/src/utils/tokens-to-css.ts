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
// Emits a `:root` block (light values) plus, when `darkValues` is supplied, a
// `[data-theme="dark"]` block — so the editor's dark-mode parsing finds the dark
// palette and can edit it. Only tokens carrying a dark variant (colors) appear
// in the dark block; mode-independent tokens (fonts, dimensions) stay light-only.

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
  darkValues?: Record<string, string>,
): string {
  const lightLines: string[] = []
  const darkLines: string[] = []
  for (const [path, varName] of Object.entries(cssVars)) {
    // `cssVars` already includes the leading `--`; normalise either form.
    const name = varName.startsWith('--') ? varName : `--${varName}`
    if (path in values) lightLines.push(`  ${name}: ${values[path]};`)
    if (darkValues && path in darkValues) darkLines.push(`  ${name}: ${darkValues[path]};`)
  }
  let css = `:root {\n${lightLines.join('\n')}\n}\n`
  if (darkLines.length > 0) {
    css += `[data-theme="dark"] {\n${darkLines.join('\n')}\n}\n`
  }
  return css
}

/**
 * Invert a token `cssVars` map into `varName -> token path`, keyed by the bare
 * variable name (no leading `--`) so it matches the parser's `BaseCssVar.name`.
 * Used on save to map each *changed* CSS var back to the token path to persist.
 */
/**
 * The full override set to persist for one editor mode: every var that is either
 * already an override (`loaded`) or whose value differs from its loaded `resolved`
 * value. Sending the FULL set rather than a session diff keeps the backend's
 * "replace" semantics from dropping overrides left untouched this session — the
 * fix for "edit A, save, edit B, save" silently discarding A.
 */
export function fullOverrideSet(
  vars: { name: string; value: string }[],
  varToPath: Record<string, string>,
  loaded: Record<string, string>,
  resolved: Record<string, string>,
): Record<string, string> {
  const set: Record<string, string> = {}
  for (const v of vars) {
    const path = varToPath[v.name]
    if (!path) continue
    if (path in loaded || v.value !== resolved[path]) set[path] = v.value
  }
  return set
}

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
