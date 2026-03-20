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
}

const BLOCK_PATTERNS: Record<string, RegExp> = {
  light: /:root\s*\{([^}]+)\}/,
  dark: /\[data-theme="dark"\]\s*\{([^}]+)\}/,
}

export function parseCssVars(source: string, mode: 'light' | 'dark' = 'light'): BaseCssVar[] {
  const vars: BaseCssVar[] = []
  const blockMatch = source.match(BLOCK_PATTERNS[mode])
  if (!blockMatch) return vars

  const body = blockMatch[1]
  const varRegex = /--([\w-]+)\s*:\s*([^;]+);/g
  let match
  while ((match = varRegex.exec(body)) !== null) {
    const name = match[1]
    const value = match[2].trim()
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
  'muted': 'Muted Text',
  'border': 'Border',
  'card-bg': 'Card Background',
  'font-family': 'Font',
  'bg-image': 'Background Image',
  'deco-image': 'Decoration Image',
  'deco-x': 'Decoration X',
  'deco-y': 'Decoration Y',
  'deco-width': 'Decoration Width',
  'deco-scale': 'Decoration Scale',
  'deco-rotate': 'Decoration Rotate',
  'deco-opacity': 'Decoration Opacity',
  'nav-bg': 'Header Background',
  'content-bg': 'Content Background',
  'footer-bg': 'Footer Background',
}

export function varLabel(name: string): string {
  return VAR_LABELS[name] ?? name.replace(/-/g, ' ').replace(/\b\w/g, c => c.toUpperCase())
}

export function colorToHex(value: string): string {
  if (/^#[0-9a-f]{6}$/i.test(value)) return value
  if (/^#[0-9a-f]{3}$/i.test(value)) {
    const r = value[1], g = value[2], b = value[3]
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
    vars: ['bg', 'bg-image'], // Rendered by BackgroundPanel, not VarFieldList
  },
  {
    key: 'body',
    label: 'Body',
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
