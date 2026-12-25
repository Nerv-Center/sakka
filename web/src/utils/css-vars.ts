export type CssVarKind = 'color' | 'size' | 'image' | 'range' | 'font' | 'text'

export interface BaseCssVar {
  name: string
  value: string
  kind: CssVarKind
}

export interface RangeMeta {
  min: number
  max: number
  step: number
  unit: string
}

export const RANGE_META: Record<string, RangeMeta> = {
  'bg-opacity':   { min: 0,   max: 1,   step: 0.05, unit: '' },
  'deco-x':       { min: -50, max: 150, step: 1,    unit: '%' },
  'deco-y':       { min: -50, max: 150, step: 1,    unit: '%' },
  'deco-width':   { min: 50,  max: 800, step: 10,   unit: 'px' },
  'deco-scale':   { min: 0,   max: 3,   step: 0.05, unit: '' },
  'deco-rotate':  { min: -180, max: 180, step: 1,   unit: 'deg' },
  'deco-opacity': { min: 0,   max: 1,   step: 0.05, unit: '' },
}

/** Variables whose kind can't be inferred from their default value
 *  (e.g. `var(--bg)` looks like text but is semantically a color). */
export const KIND_OVERRIDES: Record<string, CssVarKind> = {
  'nav-bg': 'color',
  'content-bg': 'color',
  'footer-bg': 'color',
  'font-family': 'font',
  // bg-image controls are rendered by BackgroundPanel, not VarFieldList
  'bg-size': 'text',
  'bg-position': 'text',
  'bg-repeat': 'text',
  'bg-attachment': 'text',
  'bg-opacity': 'range',
  'bg-blend': 'text',
  'bg-film': 'text',
  'bg-crush': 'text',
}

const BLOCK_PATTERNS: Record<string, RegExp> = {
  light: /:root\s*\{([^}]+)\}/,
  dark: /\[data-theme="dark"\]\s*\{([^}]+)\}/,
}

export function parseCssVars(source: string, mode: 'light' | 'dark' = 'light'): BaseCssVar[] {
  const vars: BaseCssVar[] = []
  const blockMatch = source.match(BLOCK_PATTERNS[mode]!)
  if (!blockMatch) return vars

  const body = blockMatch[1]!
  const varRegex = /--([\w-]+)\s*:\s*([^;]+);/g
  let match
  while ((match = varRegex.exec(body)) !== null) {
    const name = match[1]!
    const value = match[2]!.trim()
    const kind = KIND_OVERRIDES[name] ?? (name in RANGE_META ? 'range' : classifyValue(value))
    vars.push({ name, value, kind })
  }
  return vars
}

/** Replace a single CSS variable's value within a regex-matched block. */
export function replaceVarInBlock(
  css: string,
  blockRegex: RegExp,
  name: string,
  value: string,
): string {
  return css.replace(blockRegex, (block) =>
    block.replace(
      new RegExp(`(--${name}\\s*:\\s*)[^;]+(;)`),
      `$1${value}$2`,
    ),
  )
}

/**
 * CSS vars that must exist in :root for the theme editor to work.
 * If a theme file is missing any of these, they'll be injected with defaults.
 */
export const REQUIRED_VARS: Record<string, string> = {
  'bg-image': 'none',
  'bg-size': 'cover',
  'bg-position': 'center center',
  'bg-repeat': 'no-repeat',
  'bg-attachment': 'scroll',
  'bg-opacity': '1',
  'bg-blend': 'normal',
  'bg-film': 'none',
  'bg-crush': '0',
  'deco-image': 'none',
  'deco-x': '50%',
  'deco-y': '50%',
  'deco-width': '300px',
  'deco-scale': '1',
  'deco-rotate': '0deg',
  'deco-opacity': '1',
}

/**
 * Ensure all required CSS vars exist in the :root block.
 * Injects missing vars with their default values before the closing brace.
 */
export function ensureRequiredVars(css: string): string {
  const rootMatch = css.match(/:root\s*\{([^}]+)\}/)
  if (!rootMatch) return css

  const body = rootMatch[1]!
  const missing: string[] = []
  for (const [name, defaultVal] of Object.entries(REQUIRED_VARS)) {
    if (!new RegExp(`--${name}\\s*:`).test(body)) {
      missing.push(`    --${name}: ${defaultVal};`)
    }
  }

  if (missing.length === 0) return css

  // Insert missing vars before the closing brace of :root
  return css.replace(/:root\s*\{([^}]+)\}/, (match) =>
    match.replace(/\}$/, `${missing.join('\n')}\n}`),
  )
}

export function classifyValue(value: string): CssVarKind {
  if (/^#[0-9a-f]{3,8}$/i.test(value)) return 'color'
  if (/^rgba?\(/i.test(value)) return 'color'
  if (/^hsla?\(/i.test(value)) return 'color'
  if (/^[\d.]+(?:rem|px|em|%)$/.test(value)) return 'size'
  if (/^url\(/i.test(value) || value === 'none') return 'image'
  return 'text'
}

const VAR_LABELS: Record<string, string> = {
  'bg': 'Background',
  'fg': 'Foreground',
  'accent': 'Accent',
  'muted': 'Muted text',
  'border': 'Border',
  'card-bg': 'Card background',
  'font-family': 'Font',
  'bg-image': 'Background image',
  'bg-size': 'Background size',
  'bg-position': 'Background position',
  'bg-repeat': 'Background repeat',
  'bg-attachment': 'Background attachment',
  'bg-opacity': 'Background opacity',
  'bg-blend': 'Background blend',
  'bg-film': 'Film filter',
  'bg-crush': 'Crush blacks',
  'deco-image': 'Decoration image',
  'deco-x': 'Decoration X',
  'deco-y': 'Decoration Y',
  'deco-width': 'Decoration width',
  'deco-scale': 'Decoration scale',
  'deco-rotate': 'Decoration rotate',
  'deco-opacity': 'Decoration opacity',
  'nav-bg': 'Header background',
  'content-bg': 'Content background',
  'footer-bg': 'Footer background',
}

export function varLabel(name: string): string {
  return VAR_LABELS[name] ?? name.replace(/-/g, ' ').replace(/^\w/, c => c.toUpperCase())
}

export function colorToHex(value: string): string {
  if (/^#[0-9a-f]{6}$/i.test(value)) return value
  if (/^#[0-9a-f]{3}$/i.test(value)) {
    const r = value[1]!, g = value[2]!, b = value[3]!
    return `#${r}${r}${g}${g}${b}${b}`
  }
  return value
}

export function parseRangeValue(value: string, meta: RangeMeta): number {
  return parseFloat(value) || meta.min
}

export function formatRangeValue(num: number, meta: RangeMeta): string {
  return meta.unit ? `${num}${meta.unit}` : `${num}`
}

export interface VarGroup {
  key: string
  label: string
  icon: string
  vars: string[]
}

export const VAR_GROUPS: VarGroup[] = [
  {
    key: 'colors',
    label: 'Colors',
    icon: 'i-carbon-color-palette',
    vars: ['fg', 'accent', 'muted', 'border', 'card-bg'],
  },
  {
    key: 'typography',
    label: 'Type',
    icon: 'i-carbon-text-font',
    vars: ['font-family'],
  },
  {
    key: 'background',
    label: 'Background',
    icon: 'i-carbon-image',
    vars: ['bg', 'bg-image', 'bg-size', 'bg-position', 'bg-repeat', 'bg-attachment', 'bg-opacity', 'bg-blend', 'bg-film', 'bg-crush'], // Rendered by BackgroundPanel, not VarFieldList
  },
  {
    key: 'body',
    label: 'Content',
    icon: 'i-sakka-body',
    vars: ['content-bg', 'content-radius'], // Rendered by BodyPanel, not VarFieldList
  },
  {
    key: 'header',
    label: 'Header',
    icon: 'i-carbon-open-panel-top',
    vars: ['nav-bg'],
  },
  {
    key: 'footer',
    label: 'Footer',
    icon: 'i-carbon-open-panel-bottom',
    vars: ['footer-bg'],
  },
  {
    key: 'decoration',
    label: 'Decoration',
    icon: 'i-carbon-star',
    vars: ['deco-image', 'deco-x', 'deco-y', 'deco-width', 'deco-scale', 'deco-rotate', 'deco-opacity'],
  },
]

// Panels whose variables a token theme cannot store: they are stylesheet
// variables, not tokens, and token themes save token overrides only.
const FILE_ONLY_GROUPS = new Set(['body', 'header', 'footer'])

/** The variable groups the editor offers: all of them for a theme edited as a
 *  stylesheet, and only those whose edits can be saved for a token theme. */
export function editableVarGroups<G extends { key: string }>(groups: G[], tokenMode: boolean): G[] {
  return tokenMode ? groups.filter(g => !FILE_ONLY_GROUPS.has(g.key)) : groups
}

/** The groups of a theme edited through its tokens. Its Background panel edits
 *  effects only, so the page background colour is one of the site colours. */
export const TOKEN_VAR_GROUPS: VarGroup[] = editableVarGroups(VAR_GROUPS, true).map((group) => {
  if (group.key === 'colors') return { ...group, vars: ['bg', ...group.vars] }
  if (group.key === 'background') return { ...group, vars: group.vars.filter(name => name !== 'bg') }
  return group
})
