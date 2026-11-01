import { markRaw } from 'vue'
import type { PresetDef } from '@/components/ui/PresetPicker.vue'
import WfCards from './WfCards.vue'
import WfMagazine from './WfMagazine.vue'
import WfMasonry from './WfMasonry.vue'
import WfList from './WfList.vue'
import WfBroadsheet from './WfBroadsheet.vue'

/** Layout presets for blog-type post listings. */
export const blogLayoutPresets: PresetDef[] = [
  { slug: 'cards',      name: 'Cards',        diagram: markRaw(WfCards) },
  { slug: 'magazine',   name: 'Magazine',     diagram: markRaw(WfMagazine) },
  { slug: 'masonry',    name: 'Masonry',      diagram: markRaw(WfMasonry) },
  { slug: 'list',       name: 'List',         diagram: markRaw(WfList) },
  { slug: 'broadsheet', name: 'Broadsheet',   diagram: markRaw(WfBroadsheet) },
]
