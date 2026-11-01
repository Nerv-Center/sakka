import type { EncodingCatalog, EncodingRecipe } from '@/api/types'

export type EncodingKind = EncodingRecipe['kind']

export function cloneRecipe(recipe: EncodingRecipe): EncodingRecipe {
  return JSON.parse(JSON.stringify(recipe)) as EncodingRecipe
}

function extension(filename: string): string {
  const leaf = filename.split('/').pop() ?? filename
  const dot = leaf.lastIndexOf('.')
  return dot < 0 ? '' : leaf.slice(dot + 1).toLowerCase()
}

export function compatibleFilenames(
  filenames: string[],
  kind: EncodingKind,
  catalog: EncodingCatalog,
): { compatible: string[]; incompatible: string[] } {
  const accepted = new Set(catalog.input_extensions[kind] ?? [])
  const compatible: string[] = []
  const incompatible: string[] = []
  for (const filename of filenames) {
    ;(accepted.has(extension(filename)) ? compatible : incompatible).push(filename)
  }
  return { compatible, incompatible }
}

export function editableParams(params: unknown): [string, unknown][] {
  if (!params || typeof params !== 'object' || Array.isArray(params)) return []
  return Object.entries(params as Record<string, unknown>).filter(([key]) => key !== '_encoding')
}

const PARAM_LABELS: Record<string, string> = {
  crf: 'CRF',
  max_height: 'Maximum height',
  av1: 'Additional AV1 output',
  frame: 'Frame',
  format: 'Output format',
  engine: 'Render engine',
}

/** The label the recipe form shows for a job parameter, or the key when the form has none. */
export function paramLabel(key: string): string {
  return PARAM_LABELS[key] ?? key
}

export function encodingLabel(params: unknown): string | null {
  if (!params || typeof params !== 'object' || Array.isArray(params)) return null
  const metadata = (params as Record<string, unknown>)._encoding
  if (!metadata || typeof metadata !== 'object' || Array.isArray(metadata)) return null
  const preset = (metadata as Record<string, unknown>).preset
  if (preset && typeof preset === 'object' && !Array.isArray(preset)) {
    const name = (preset as Record<string, unknown>).name
    if (typeof name === 'string' && name.trim()) return name
  }
  return 'Custom encode'
}
