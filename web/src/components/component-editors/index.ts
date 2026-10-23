import { markRaw } from 'vue'
import type { ComponentEditor } from './types'
import SpoilerConfig from './SpoilerConfig.vue'
import * as spoiler from './spoiler'
import CarouselConfig from './CarouselConfig.vue'
import * as carousel from './carousel'
import CompareConfig from './CompareConfig.vue'
import * as compare from './compare'
import FigureConfig from './FigureConfig.vue'
import * as figure from './figure'
import CardsConfig from './CardsConfig.vue'
import * as cards from './cards'
import ShapeConfig from './ShapeConfig.vue'
import * as shape from './shape'
import ButtonsConfig from './ButtonsConfig.vue'
import * as buttons from './buttons'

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
  compare: {
    groups: compare.groups,
    component: markRaw(CompareConfig),
    syncPreview: compare.syncPreview,
    onConfigChange: compare.onConfigChange,
  },
  figure: {
    groups: figure.groups,
    component: markRaw(FigureConfig),
    syncPreview: figure.syncPreview,
    onConfigChange: figure.onConfigChange,
  },
  cards: {
    groups: cards.groups,
    component: markRaw(CardsConfig),
    syncPreview: cards.syncPreview,
    onConfigChange: cards.onConfigChange,
  },
  shape: {
    groups: shape.groups,
    component: markRaw(ShapeConfig),
    syncPreview: shape.syncPreview,
    onConfigChange: shape.onConfigChange,
  },
  buttons: {
    groups: buttons.groups,
    component: markRaw(ButtonsConfig),
    syncPreview: buttons.syncPreview,
    onConfigChange: buttons.onConfigChange,
  },
}
