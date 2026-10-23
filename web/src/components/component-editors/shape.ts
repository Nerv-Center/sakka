import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import type { PostFn, InjectVarFn } from './types'

export const groups: UiEditorGroup[] = [
  { key: 'corners', label: 'Corners', icon: 'i-carbon-shape-join' },
]

export const PRESETS = ['sharp', 'soft', 'rounded'] as const

// Same scale the build writes (shape_radii in engine/src/api/components.rs).
const RADII: Record<string, [string, string, string]> = {
  sharp: ['0', '0', '0'],
  soft: ['0.5rem', '0.25rem', '0.75rem'],
  rounded: ['0.75rem', '0.375rem', '1rem'],
}

function applyAll(config: Record<string, string>, inject: InjectVarFn) {
  const [r, rs, rl] = RADII[config.preset ?? 'soft'] ?? RADII.soft!
  inject('--radius', r)
  inject('--radius-sm', rs)
  inject('--radius-lg', rl)
}

export function onConfigChange(
  _key: string, _value: string, config: Record<string, string>,
  _post: PostFn, inject: InjectVarFn,
) {
  applyAll(config, inject)
}

export function syncPreview(config: Record<string, string>, _post: PostFn, inject: InjectVarFn) {
  applyAll(config, inject)
}
