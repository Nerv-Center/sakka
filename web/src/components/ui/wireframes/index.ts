import { markRaw } from 'vue'
import type { PresetDef } from '@/components/ui/PresetPicker.vue'
import WfCards from './WfCards.vue'
import WfMagazine from './WfMagazine.vue'
import WfMasonry from './WfMasonry.vue'
import WfList from './WfList.vue'
import WfBroadsheet from './WfBroadsheet.vue'

/** Layout presets for blog-type post listings. */
export const blogLayoutPresets: PresetDef[] = [
  { slug: 'cards',      name: 'Cards',      description: 'Grid of post cards',    diagram: markRaw(WfCards) },
  { slug: 'magazine',   name: 'Magazine',    description: 'Hero feature + grid',   diagram: markRaw(WfMagazine) },
  { slug: 'masonry',    name: 'Masonry',     description: 'Visual gallery',        diagram: markRaw(WfMasonry) },
  { slug: 'list',       name: 'List',        description: 'Dense text list',       diagram: markRaw(WfList) },
  { slug: 'broadsheet', name: 'Broadsheet',  description: 'Newspaper layout',      diagram: markRaw(WfBroadsheet) },
]
