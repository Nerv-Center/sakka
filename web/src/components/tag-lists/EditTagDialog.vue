<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { updateTag, type ListKind, type ListOwnerSpace, type ListTag, type TagPatch } from '@/api/tag-lists'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FormField from '@/components/ui/FormField.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { failureText } from './failure'
import KindChip from './KindChip.vue'
import { useTagSearch } from './useTagSearch'

/**
 * Edits a tag's name, aliases and implied tags as a draft. Nothing is sent until Save, which sends every difference
 * in one request that the server applies completely or not at all; Cancel, Escape and the close button discard the
 * draft. Implied tags are identified by id: tag names are only unique within a kind. `saved` reports a successful
 * Save. A built-in list's tags cannot be given implications or deleted.
 */
const props = defineProps<{
  space: ListOwnerSpace
  list: number
  tag: ListTag
  kind: ListKind | undefined
  kinds: ListKind[]
  builtin: boolean
  canDeleteOrMerge: boolean
}>()
const emit = defineEmits<{ saved: []; close: []; delete: [] }>()
const { t } = useI18n()

interface Implied { id: number; name: string; kind: number }

const name = ref(props.tag.name)
const aliases = ref([...props.tag.aliases])
const implies = ref<Implied[]>(props.tag.implies.map(({ id, name, kind }) => ({ id, name, kind })))
const busy = ref(false)
const error = ref('')
const nameError = ref('')
const aliasError = ref('')
const nameInput = ref<HTMLInputElement | null>(null)

const { results, failed, pending, search } = useTagSearch(props.space, props.list)
const kindById = computed(() => new Map(props.kinds.map(kind => [kind.id, kind])))
const kindName = (id: number) => kindById.value.get(id)?.name ?? ''
const kindHue = (id: number) => kindById.value.get(id)?.hue ?? 'grey'

const implicationOptions = computed(() => {
  const taken = new Set([props.tag.id, ...implies.value.map(i => i.id)])
  return results.value.filter(c => !taken.has(c.id)).map(c => ({ name: c.name, slug: String(c.id), kindName: kindName(c.kind) }))
})
const loadFailed = computed(() => failed.value ? t('tagLists.tags.loadFailed') : '')

/** The differences between the draft and the tag; empty fields are left out. */
const changes = computed<TagPatch>(() => {
  const patch: TagPatch = {}
  const trimmed = name.value.trim()
  if (trimmed !== props.tag.name) patch.name = trimmed
  const addedAliases = aliases.value.filter(alias => !props.tag.aliases.includes(alias))
  const removedAliases = props.tag.aliases.filter(alias => !aliases.value.includes(alias))
  if (addedAliases.length) patch.add_aliases = addedAliases
  if (removedAliases.length) patch.remove_aliases = removedAliases
  const draftIds = implies.value.map(i => i.id)
  const tagIds = props.tag.implies.map(i => i.id)
  const addedIds = draftIds.filter(id => !tagIds.includes(id))
  const removedIds = tagIds.filter(id => !draftIds.includes(id))
  if (addedIds.length) patch.add_implications = addedIds
  if (removedIds.length) patch.remove_implications = removedIds
  return patch
})
const canSave = computed(() => name.value.trim() !== '' && Object.keys(changes.value).length > 0 && !busy.value)

function setAliases(next: string | string[]) {
  aliases.value = Array.isArray(next) ? [...next] : [next]
}

/** The picker only adds: its value is the id of the picked tag. */
function addImplication(value: string | string[]) {
  const picked = Number(Array.isArray(value) ? value[value.length - 1] : value)
  const target = results.value.find(c => c.id === picked)
  if (target && !implies.value.some(i => i.id === picked)) implies.value.push({ id: target.id, name: target.name, kind: target.kind })
}
function removeImplication(id: number) {
  implies.value = implies.value.filter(i => i.id !== id)
}

async function save() {
  if (!canSave.value) return
  busy.value = true
  error.value = ''
  nameError.value = ''
  aliasError.value = ''
  const patch = changes.value
  try {
    await updateTag(props.space, props.list, props.tag.id, patch)
    emit('saved')
    emit('close')
  } catch (e) {
    const message = failureText(t, 'tagLists.editTag.saveFailed', e)
    const reason = e instanceof Error ? e.message : ''
    // The server quotes the name or alias it refused; the message goes under that field.
    if (patch.name !== undefined && reason.includes(`"${patch.name}"`)) nameError.value = message
    else if (patch.add_aliases?.some(alias => reason.includes(`"${alias}"`))) aliasError.value = message
    else error.value = message
  } finally {
    busy.value = false
    if (nameError.value) { await nextTick(); nameInput.value?.focus() }
  }
}
</script>

<template>
  <BaseModal :title="t('tagLists.editTag.title')" width="520px" :dismissible="!busy" initial-focus="input" @close="emit('close')">
    <div class="px-5 py-4 space-y-4">
      <ErrorBanner v-if="error || loadFailed" :message="error || loadFailed" @dismiss="error = ''" />
      <FormField :label="t('tagLists.editTag.name')" :hint="nameError" :invalid="nameError !== ''">
        <template #default="{ id, hintId }">
          <input
            :id="id" ref="nameInput" v-model="name" type="text" class="input-base" :disabled="busy" data-testid="tag-name"
            :aria-invalid="nameError !== '' || undefined" :aria-describedby="nameError ? hintId : undefined" @keydown.enter.prevent="save"
          />
        </template>
      </FormField>
      <div v-if="kind">
        <div class="block text-xs text-admin-muted mb-1">{{ t('tagLists.editTag.kind') }}</div>
        <KindChip :name="kind.name" :hue="kind.hue" />
      </div>
      <FormField :label="t('tagLists.editTag.aliases')" :hint="aliasError" :invalid="aliasError !== ''" data-field="aliases">
        <SearchSelect
          :model-value="aliases" :options="[]" multiple creatable enter-only :disabled="busy" full-width data-testid="tag-aliases"
          :aria-label="t('tagLists.editTag.aliases')" :placeholder="t('tagLists.editTag.addAlias')"
          :chip-remove-label="alias => t('tagLists.editTag.removeAlias', { name: alias })"
          @update:model-value="setAliases"
        />
      </FormField>
      <FormField v-if="!builtin" :label="t('tagLists.editTag.implies')">
        <div data-testid="tag-implies">
          <ul v-if="implies.length" class="flex flex-wrap gap-1.5 mb-2 p-0 list-none">
            <li v-for="implied in implies" :key="implied.id" data-testid="tag-implied" :data-id="implied.id" :title="kindName(implied.kind) || undefined">
              <KindChip
                :name="implied.name" :hue="kindHue(implied.kind)" removable
                :remove-label="t('tagLists.editTag.removeImplication', { name: implied.name })" @remove="removeImplication(implied.id)"
              />
            </li>
          </ul>
          <SearchSelect
            :model-value="[]" :options="implicationOptions" secondary-key="kindName" remote multiple :loading="pending" :disabled="busy" full-width
            :aria-label="t('tagLists.editTag.implies')" :placeholder="t('tagLists.editTag.addImplication')"
            @search="search" @update:model-value="addImplication"
          />
        </div>
      </FormField>
      <div class="text-xs text-admin-muted">{{ t('tagLists.editTag.onMediaItems', tag.media_items) }}</div>
    </div>
    <template #footer>
      <span v-if="!builtin" class="mr-auto" :title="canDeleteOrMerge ? undefined : t('tagLists.editor.adminOnly')">
        <button type="button" class="btn-secondary text-admin-danger-text flex items-center gap-1.5" :disabled="busy || !canDeleteOrMerge" @click="emit('delete')">
          <span class="i-carbon-trash-can" aria-hidden="true" />{{ t('tagLists.tags.deleteAction') }}
        </button>
      </span>
      <button type="button" class="btn-secondary" :disabled="busy" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button type="button" class="btn-primary" data-testid="tag-save" :disabled="!canSave" @click="save">{{ t('common.save') }}</button>
    </template>
  </BaseModal>
</template>
