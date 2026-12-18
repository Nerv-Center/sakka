<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getTagImpact, mergeTag, type ListKind, type ListOwnerSpace, type ListTag, type TagImpact } from '@/api/tag-lists'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FormField from '@/components/ui/FormField.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { toErrorMessage } from '@/utils/error'
import { failureText } from './failure'
import { mergeMessage } from './impact-text'
import { useTagSearch } from './useTagSearch'

/** Moves every media item of a tag to another tag of the same list; the merged tag's name becomes an alias of the target. */
const props = defineProps<{ space: ListOwnerSpace; list: number; tag: ListTag; kinds: ListKind[] }>()
const emit = defineEmits<{ merged: []; close: [] }>()
const { t } = useI18n()

const { results, failed, pending, search } = useTagSearch(props.space, props.list)
const impact = ref<TagImpact | null>(null)
const target = ref('')
const chosen = ref<{ name: string; slug: string; kindName: string } | null>(null)
const busy = ref(false)
const error = ref('')

onMounted(async () => {
  try {
    impact.value = await getTagImpact(props.space, props.list, props.tag.id)
  } catch (e) {
    error.value = toErrorMessage(e, t('tagLists.tags.loadFailed'))
  }
})

const options = computed(() => {
  const kindNames = new Map(props.kinds.map(kind => [kind.id, kind.name]))
  const found = results.value.filter(c => c.id !== props.tag.id).map(c => ({ name: c.name, slug: String(c.id), kindName: kindNames.get(c.kind) ?? '' }))
  const picked = chosen.value
  return picked && !found.some(o => o.slug === picked.slug) ? [picked, ...found] : found
})
const targetName = computed(() => chosen.value?.name ?? '')

function choose(value: string | string[]) {
  const slug = Array.isArray(value) ? (value[0] ?? '') : value
  target.value = slug
  chosen.value = options.value.find(o => o.slug === slug) ?? null
}
const loadFailed = computed(() => failed.value ? t('tagLists.tags.loadFailed') : '')
const summary = computed(() => impact.value && targetName.value ? mergeMessage(t, impact.value, props.tag.name, targetName.value) : '')

async function merge() {
  if (!target.value || busy.value) return
  busy.value = true
  error.value = ''
  try {
    await mergeTag(props.space, props.list, props.tag.id, Number(target.value))
    emit('merged')
  } catch (e) {
    error.value = failureText(t, 'tagLists.merge.failed', e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <BaseModal :title="t('tagLists.merge.title', { name: tag.name })" width="480px" :dismissible="!busy" @close="emit('close')">
    <div class="px-5 py-4 space-y-4">
      <ErrorBanner v-if="error || loadFailed" :message="error || loadFailed" @dismiss="error = ''" />
      <FormField :label="t('tagLists.merge.into')">
        <SearchSelect
          :model-value="target" :options="options" secondary-key="kindName" remote :loading="pending" :placeholder="t('tagLists.merge.choose')" :clearable="false" :disabled="busy" full-width size="lg"
          :aria-label="t('tagLists.merge.into')" @search="search" @update:model-value="choose"
        />
      </FormField>
      <p v-if="summary" class="m-0 text-sm text-admin-fg" data-testid="merge-summary">{{ summary }}</p>
    </div>
    <template #footer>
      <button type="button" class="btn-secondary" :disabled="busy" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button type="button" class="btn-primary" data-testid="merge-confirm" :disabled="busy || !target" @click="merge">{{ t('tagLists.merge.action') }}</button>
    </template>
  </BaseModal>
</template>
