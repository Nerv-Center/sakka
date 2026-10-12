import type { EncodingRecipe } from '@/api/types'
import type { EncodingKind } from './recipe'

export function recipeForKind(kind: EncodingKind): EncodingRecipe {
  return {
    version: 1,
    kind,
    quality: 80,
    video: kind === 'video'
      ? { normalize: true, optimize: true, crf: 23, av1: false, max_height: 0 }
      : null,
    blender: kind === 'blender'
      ? { frame: 1, format: 'png', engine: null }
      : null,
  }
}
