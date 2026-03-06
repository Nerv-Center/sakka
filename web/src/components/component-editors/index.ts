import { markRaw } from 'vue'
import type { ComponentEditor } from './types'
import SpoilerConfig from './SpoilerConfig.vue'
import * as spoiler from './spoiler'
import CarouselConfig from './CarouselConfig.vue'
import * as carousel from './carousel'

export type { ComponentEditor } from './types'

export const EDITORS: Record<string, ComponentEditor> = {
  spoiler: {
    groups: spoiler.groups,
    component: markRaw(SpoilerConfig),
    syncPreview: spoiler.syncPreview,
    onConfigChange: spoiler.onConfigChange,
    onGroupChange: spoiler.onGroupChange,
  },
  carousel: {
    groups: carousel.groups,
    component: markRaw(CarouselConfig),
    syncPreview: carousel.syncPreview,
    onConfigChange: carousel.onConfigChange,
  },
}
