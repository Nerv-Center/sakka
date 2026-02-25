export type CssVarKind = 'color' | 'size' | 'image' | 'text'

export interface BaseCssVar {
  name: string
  value: string
  kind: CssVarKind
}

export interface OverrideCssVar {
  name: string
  defaultValue: string
  override: string | null
  kind: CssVarKind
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
    vars.push({ name, value, kind: classifyValue(value) })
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
