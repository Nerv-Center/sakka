<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { listSpaces } from '@/api/client'
import {
  getListSpaces, offerList, setOfferedToAll, withdrawList,
  type ListOwnerSpace, type ListSpaceRow,
} from '@/api/tag-lists'
import DataTable from '@/components/ui/DataTable.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FormField from '@/components/ui/FormField.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import { toErrorMessage } from '@/utils/error'
import { failureText } from './failure'

/**
 * The spaces a list is offered to and the ones that added it. Only an instance list is offered to all spaces.
 * Spaces the signed-in user cannot see are not named; the ones that added the list are counted.
 */
const props = defineProps<{ space: ListOwnerSpace; list: number }>()
const emit = defineEmits<{ changed: [] }>()
const { t } = useI18n()

const rows = ref<ListSpaceRow[]>([])
const hiddenAdded = ref(0)
const offeredToAll = ref(false)
const allSpaces = ref<{ slug: string; name: string }[]>([])
const loading = ref(true)
const busy = ref(false)
const error = ref('')
const pick = ref('')

async function load() {
  try {
    const [found, spaces] = await Promise.all([getListSpaces(props.space, props.list), listSpaces()])
    rows.value = found.spaces
    hiddenAdded.value = found.hidden_added
    offeredToAll.value = found.offered_to_all
    allSpaces.value = spaces
  } catch (e) {
    error.value = toErrorMessage(e, t('tagLists.editor.notFound'))
  } finally {
    loading.value = false
  }
}
onMounted(load)

const columns = computed(() => [
  { key: 'name', label: t('tagLists.spaces.space'), sortable: false },
  { key: 'state', label: t('tagLists.spaces.state'), sortable: false },
  { key: '_actions', label: '', sortable: false },
])

// The owner cannot be offered its own list, and a space already in the table has been offered it.
const options = computed(() => {
  const listed = new Set(rows.value.map(row => row.slug))
  return allSpaces.value.filter(s => s.slug !== props.space && !listed.has(s.slug)).map(s => ({ name: s.name, slug: s.slug }))
})

async function run(action: () => Promise<void>) {
  busy.value = true
  error.value = ''
  try {
    await action()
    await load()
    emit('changed')
  } catch (e) {
    error.value = failureText(t, 'tagLists.spaces.actionFailed', e)
  } finally {
    busy.value = false
  }
}

const toggleAll = (on: boolean) => run(() => setOfferedToAll(props.list, on))
const withdraw = (slug: string) => run(() => withdrawList(props.space, props.list, slug))
function offer(slug: string | string[]) {
  const target = Array.isArray(slug) ? slug[0] : slug
  pick.value = ''
  if (target) run(() => offerList(props.space, props.list, target))
}
const stateLabel = (row: ListSpaceRow) => row.added ? t('tagLists.spaces.added') : t('tagLists.spaces.offered')
</script>

<template>
  <div>
    <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
    <LoadingPlaceholder v-if="loading" :text="t('tagLists.loading')" />
    <template v-else>
      <SectionCard v-if="space === null" class="mb-3">
        <FormField layout="row" :label="t('tagLists.spaces.offerAll')">
          <ToggleSwitch :model-value="offeredToAll" :disabled="busy" :aria-label="t('tagLists.spaces.offerAll')" @update:model-value="toggleAll" />
        </FormField>
      </SectionCard>
      <div class="mb-3 spaces-picker">
        <SearchSelect
          v-model="pick" :options="options" :clearable="false" :disabled="busy" full-width
          :aria-label="t('tagLists.spaces.offerLabel')" :placeholder="t('tagLists.spaces.offerTo')"
          @update:model-value="offer"
        />
      </div>
      <DataTable :rows="rows" :columns="columns" :key-fn="row => row.slug">
        <template #row="{ row }">
          <td class="px-4 py-2.5 font-medium text-admin-fg">{{ row.name }}</td>
          <td class="px-4 py-2.5 text-sm">{{ stateLabel(row) }}</td>
          <td class="px-4 py-2.5 text-right">
            <button type="button" class="btn-secondary text-xs" :disabled="busy" :aria-label="t('tagLists.spaces.withdrawLabel', { name: row.name })" @click="withdraw(row.slug)">{{ t('tagLists.spaces.withdraw') }}</button>
          </td>
        </template>
        <template #card="{ row }">
          <div class="flex items-center gap-2">
            <span class="font-medium text-sm text-admin-fg min-w-0 truncate">{{ row.name }}</span>
            <span class="text-xs text-admin-muted">{{ stateLabel(row) }}</span>
            <div class="flex-1" />
            <button type="button" class="btn-secondary text-xs" :disabled="busy" :aria-label="t('tagLists.spaces.withdrawLabel', { name: row.name })" @click="withdraw(row.slug)">{{ t('tagLists.spaces.withdraw') }}</button>
          </div>
        </template>
        <template #empty>
          <div class="text-sm text-admin-muted">{{ t('tagLists.spaces.empty') }}</div>
        </template>
      </DataTable>
      <p v-if="hiddenAdded > 0" class="text-xs text-admin-muted mt-2 mb-0">{{ t('tagLists.spaces.hiddenAdded', hiddenAdded) }}</p>
    </template>
  </div>
</template>

<style scoped>
.spaces-picker { max-width: 320px; }
</style>
