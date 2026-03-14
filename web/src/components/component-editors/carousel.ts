import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import type { PostFn, InjectVarFn } from './types'

export const groups: UiEditorGroup[] = [
  { key: 'layout',    label: 'Layout',    icon: 'i-carbon-fit-to-screen' },
  { key: 'controls',  label: 'Controls',  icon: 'i-carbon-touch-interaction' },
  { key: 'animation', label: 'Animation', icon: 'i-carbon-movement' },
]

export function onConfigChange(
  key: string, value: string, _config: Record<string, string>,
  post: PostFn, inject: InjectVarFn,
) {
  if (key === 'transition_speed') inject('--carousel-transition', `${value}ms`)
  if (key === 'max_height') inject('--carousel-max-height', `${value}px`)
  if (key === 'show_arrows') post({ type: 'set-carousel-arrows', value })
  if (key === 'show_dots') post({ type: 'set-carousel-dots', value })
  if (key === 'object_fit') inject('--carousel-object-fit', value)
}

export function syncPreview(
  config: Record<string, string>, post: PostFn, inject: InjectVarFn,
) {
  const speed = config.transition_speed
  if (speed !== undefined) inject('--carousel-transition', `${speed}ms`)
  const height = config.max_height
  if (height !== undefined) inject('--carousel-max-height', `${height}px`)
  const arrows = config.show_arrows
  if (arrows !== undefined) post({ type: 'set-carousel-arrows', value: arrows })
  const dots = config.show_dots
  if (dots !== undefined) post({ type: 'set-carousel-dots', value: dots })
  const fit = config.object_fit
  if (fit !== undefined) inject('--carousel-object-fit', fit)
}
