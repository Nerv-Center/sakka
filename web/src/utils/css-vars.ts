export type CssVarKind = 'color' | 'size' | 'image' | 'range' | 'text'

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
  'max-width':    { min: 30,  max: 120, step: 1,    unit: 'rem' },
  'deco-x':       { min: -50, max: 150, step: 1,    unit: '%' },
  'deco-y':       { min: -50, max: 150, step: 1,    unit: '%' },
  'deco-width':   { min: 50,  max: 800, step: 10,   unit: 'px' },
  'deco-scale':   { min: 0,   max: 3,   step: 0.05, unit: '' },
  'deco-rotate':  { min: -180, max: 180, step: 1,   unit: 'deg' },
  'deco-opacity': { min: 0,   max: 1,   step: 0.05, unit: '' },
}

export function parseCssVars(source: string): BaseCssVar[] {
  const vars: BaseCssVar[] = []
  const rootMatch = source.match(/:root\s*\{([^}]+)\}/)
  if (!rootMatch) return vars

  const body = rootMatch[1]
  const varRegex = /--([\w-]+)\s*:\s*([^;]+);/g
  let match
  while ((match = varRegex.exec(body)) !== null) {
    const name = match[1]
    const value = match[2].trim()
    const kind = name in RANGE_META ? 'range' : classifyValue(value)
    vars.push({ name, value, kind })
  }
  return vars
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
  'max-width': 'Max Width',
  'font-family': 'Font Family',
  'bg-image': 'Background Image',
  'deco-image': 'Decoration Image',
  'deco-x': 'Decoration X',
  'deco-y': 'Decoration Y',
  'deco-width': 'Decoration Width',
  'deco-scale': 'Decoration Scale',
  'deco-rotate': 'Decoration Rotate',
  'deco-opacity': 'Decoration Opacity',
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
    vars: ['bg', 'fg', 'accent', 'muted', 'border', 'card-bg'],
  },
  {
    key: 'typography',
    label: 'Type',
    icon: 'i-carbon-text-font',
    vars: ['font-family'],
  },
  {
    key: 'layout',
    label: 'Layout',
    icon: 'i-carbon-grid',
    vars: ['max-width'],
  },
  {
    key: 'background',
    label: 'Background',
    icon: 'i-carbon-image',
    vars: ['bg-image'],
  },
  {
    key: 'decoration',
    label: 'Decoration',
    icon: 'i-carbon-star',
    vars: ['deco-image', 'deco-x', 'deco-y', 'deco-width', 'deco-scale', 'deco-rotate', 'deco-opacity'],
  },
]
