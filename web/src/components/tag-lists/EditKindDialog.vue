<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { createKind, updateKind, type Cardinality, type ListKind } from '@/api/tag-lists'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FormField from '@/components/ui/FormField.vue'
import OptionSelect from '@/components/ui/OptionSelect.vue'
import { KIND_HUES } from '@/utils/kind-colours'
import { failureText, isNameRefusal } from './failure'
import KindChip from './KindChip.vue'

/** A new kind (`kind` is null: a name and how many of its tags a media item can carry) or an existing one (also its colour). */
const props = defineProps<{ space: string | null; list: number; kind: ListKind | null }>()
const emit = defineEmits<{ saved: []; close: [] }>()
const { t } = useI18n()

const name = ref(props.kind?.name ?? '')
const cardinality = ref<string>(props.kind?.cardinality ?? 'many')
const hue = ref(props.kind?.hue ?? 'grey')
const saving = ref(false)
const error = ref('')
const nameError = ref('')
const nameInput = ref<HTMLInputElement | null>(null)

const cardinalityOptions = computed(() => [
  { value: 'many', label: t('tagLists.kinds.anyNumber') },
  { value: 'one', label: t('tagLists.kinds.one') },
])
const previewName = computed(() => name.value.trim() || props.kind?.name || '')

async function save() {
  const trimmed = name.value.trim()
  if (!trimmed || saving.value) return
  saving.value = true
  error.value = ''
  nameError.value = ''
  const patch: { name?: string; cardinality?: Cardinality; hue?: string } = {}
  try {
    if (props.kind === null) {
      await createKind(props.space, props.list, { name: trimmed, cardinality: cardinality.value as Cardinality })
    } else {
      if (trimmed !== props.kind.name) patch.name = trimmed
      if (cardinality.value !== props.kind.cardinality) patch.cardinality = cardinality.value as Cardinality
      if (hue.value !== props.kind.hue) patch.hue = hue.value
      if (Object.keys(patch).length === 0) { emit('close'); return }
      await updateKind(props.space, props.list, props.kind.id, patch)
    }
    emit('saved')
  } catch (e) {
    const message = failureText(t, 'tagLists.kinds.saveFailed', e)
    // A name clash and a refused per-item count are both 409. The refusal is tied to the name only when the
    // request could not have been refused for the count: a new kind, or an edit that leaves the count alone.
    if (isNameRefusal(e) && (props.kind === null || (patch.name !== undefined && patch.cardinality === undefined))) nameError.value = message
    else error.value = message
  } finally {
    saving.value = false
    if (nameError.value) { await nextTick(); nameInput.value?.focus() }
  }
}
</script>

<template>
  <BaseModal :title="kind ? t('tagLists.kinds.editTitle') : t('tagLists.kinds.new')" width="480px" :dismissible="!saving" initial-focus="input" @close="emit('close')">
    <div class="px-5 py-4 space-y-4">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
      <FormField :label="t('tagLists.kinds.name')" :hint="nameError" :invalid="nameError !== ''">
        <template #default="{ id, hintId }">
          <input :id="id" ref="nameInput" v-model="name" type="text" class="input-base" :disabled="saving" :aria-invalid="nameError !== '' || undefined" :aria-describedby="nameError ? hintId : undefined" @keydown.enter.prevent="save" />
        </template>
      </FormField>
      <FormField :label="t('tagLists.kinds.perItem')">
        <OptionSelect v-model="cardinality" :options="cardinalityOptions" :aria-label="t('tagLists.kinds.perItem')" :clearable="false" :disabled="saving" size="lg" />
      </FormField>
      <template v-if="kind">
        <div>
          <div class="block text-xs text-admin-muted mb-1">{{ t('tagLists.kinds.colour') }}</div>
          <div class="flex flex-wrap gap-2" role="radiogroup" :aria-label="t('tagLists.kinds.colour')">
            <button
              v-for="option in KIND_HUES" :key="option" type="button" role="radio"
              class="swatch" :class="{ 'swatch-on': hue === option }"
              :style="{ '--kf': `var(--kind-${option}-fill)`, '--kl': `var(--kind-${option}-line)` }"
              :aria-checked="hue === option" :aria-label="t(`tagLists.kinds.hues.${option}`)" :title="t(`tagLists.kinds.hues.${option}`)"
              :disabled="saving" @click="hue = option"
            />
          </div>
        </div>
        <div>
          <div class="block text-xs text-admin-muted mb-1">{{ t('tagLists.kinds.preview') }}</div>
          <div class="flex flex-wrap gap-1" data-testid="kind-preview">
            <KindChip :name="previewName" :hue="hue" />
            <KindChip :name="previewName" :hue="hue" suggested />
          </div>
        </div>
      </template>
    </div>
    <template #footer>
      <button type="button" class="btn-secondary" :disabled="saving" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button type="button" class="btn-primary" data-testid="kind-save" :disabled="saving || !name.trim()" @click="save">{{ t('common.save') }}</button>
    </template>
  </BaseModal>
</template>

<style scoped>
.swatch { width: 28px; height: 28px; border-radius: 999px; border: 2px solid var(--kl); background: var(--kf); cursor: pointer; padding: 0; }
.swatch:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.swatch-on { box-shadow: 0 0 0 2px var(--admin-surface), 0 0 0 4px var(--admin-fg); }
.swatch:disabled { cursor: default; opacity: .6; }
</style>
