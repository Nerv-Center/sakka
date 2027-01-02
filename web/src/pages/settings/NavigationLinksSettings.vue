<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useSettingCommit } from '@/composables/useSettingCommit'
import { reportUnsavedWork } from '@/utils/unsaved-work'
import { INSTANCE_SCOPE } from '@/settings/scope'
import SectionCard from '@/components/ui/SectionCard.vue'
import FormField from '@/components/ui/FormField.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{ initialValue: unknown }>()
const { t } = useI18n()
const copy = 'settings.brandingSettings.navigation.'
type NavLink = { label: string; url: string; icon?: string; [key: string]: unknown }

function parseLinks(raw: unknown): NavLink[] {
  const parsed: unknown = typeof raw === 'string' ? JSON.parse(raw || '[]') : raw ?? []
  if (!Array.isArray(parsed) || parsed.some(link => !link || typeof link !== 'object'
    || typeof link.label !== 'string' || typeof link.url !== 'string'
    || (link.icon !== undefined && typeof link.icon !== 'string'))) throw new Error('Invalid navigation links')
  // Copy entries and retain any additional fields saved by another client.
  return parsed.map(link => ({ ...link }))
}

const loadError = ref(false)
let initial: NavLink[] = []
try { initial = parseLinks(props.initialValue) } catch { loadError.value = true }
let nextId = 0
const rows = ref(initial.map(link => ({ id: nextId++, link })))
const { stored, state, error, busy, commit, clear } = useSettingCommit({
  scope: INSTANCE_SCOPE,
  key: 'site.nav_links',
  initial: JSON.stringify(initial),
  mode: 'text',
  canCommit: () => !loadError.value,
  fallbackError: t(copy + 'saveError'),
})
const serialized = computed(() => JSON.stringify(rows.value.map(row => row.link)))
const dirty = computed(() => serialized.value !== stored.value)
reportUnsavedWork(() => dirty.value)
const validationError = ref(false)

function _handleAdd() {
  rows.value.push({ id: nextId++, link: { label: '', url: '' } })
}
function _handleMove(index: number, direction: -1 | 1) {
  const target = index + direction
  if (target < 0 || target >= rows.value.length) return
  const [row] = rows.value.splice(index, 1)
  rows.value.splice(target, 0, row!)
}
function _handleReset() {
  rows.value = parseLinks(stored.value).map(link => ({ id: nextId++, link }))
  validationError.value = false
  clear()
}
async function _handleSave() {
  validationError.value = rows.value.some(({ link }) => !link.label.trim() || !link.url.trim())
  if (loadError.value || validationError.value || busy.value || !dirty.value) return
  await commit(serialized.value)
}
</script>

<template>
  <SectionCard data-setting-id="nav-links" class="navigation-settings" :title="t(copy + 'title')">
    <ErrorBanner v-if="loadError" :message="t(copy + 'loadError')" :dismissible="false" />
    <form v-else @submit.prevent="_handleSave">
      <ErrorBanner v-if="error" role="alert" :message="error" @dismiss="clear" />
      <ErrorBanner v-if="validationError" role="alert" :message="t(copy + 'incomplete')" @dismiss="validationError = false" />
      <fieldset :disabled="busy" class="navigation-fields">
        <EmptyState v-if="!rows.length" compact>{{ t(copy + 'empty') }}</EmptyState>
        <div v-for="(row, index) in rows" :key="row.id" class="navigation-row">
          <div class="link-fields">
            <FormField :label="t(copy + 'label')" v-slot="{ id }">
              <input :id="id" v-model="row.link.label" type="text" required class="input-base" />
            </FormField>
            <FormField :label="t(copy + 'url')" v-slot="{ id }">
              <input :id="id" v-model="row.link.url" type="text" required class="input-base" placeholder="/about or https://…" />
            </FormField>
            <FormField :label="t(copy + 'icon')" v-slot="{ id }">
              <input :id="id" v-model="row.link.icon" type="text" class="input-base" />
            </FormField>
          </div>
          <div class="link-actions">
            <button type="button" class="link-action" :disabled="index === 0" :aria-label="t(copy + 'moveUp', { number: index + 1 })" :title="t(copy + 'moveUp', { number: index + 1 })" @click="_handleMove(index, -1)"><span class="i-carbon-chevron-up" /></button>
            <button type="button" class="link-action" :disabled="index === rows.length - 1" :aria-label="t(copy + 'moveDown', { number: index + 1 })" :title="t(copy + 'moveDown', { number: index + 1 })" @click="_handleMove(index, 1)"><span class="i-carbon-chevron-down" /></button>
            <button type="button" class="link-action remove-link" :aria-label="t(copy + 'remove', { number: index + 1 })" :title="t(copy + 'remove', { number: index + 1 })" @click="rows.splice(index, 1)"><span class="i-carbon-trash-can" /></button>
          </div>
        </div>
        <div class="navigation-actions">
          <button type="button" class="btn-secondary" @click="_handleAdd">{{ t(copy + 'add') }}</button>
          <span v-if="state === 'saved' && !dirty" role="status" class="text-xs text-admin-muted">{{ t(copy + 'saved') }}</span>
          <div v-if="dirty || busy" class="save-actions">
            <button type="button" class="btn-secondary" @click="_handleReset">{{ t(copy + 'reset') }}</button>
            <button type="submit" class="btn-primary">{{ t(copy + (busy ? 'saving' : 'save')) }}</button>
          </div>
        </div>
      </fieldset>
    </form>
  </SectionCard>
</template>

<style scoped>
.navigation-settings { container: navigation-settings / inline-size; min-width: 0; }
.navigation-fields { border: 0; padding: 0; margin: 0; min-width: 0; display: grid; gap: 1rem; }
.navigation-row { display: flex; flex-wrap: wrap; align-items: end; gap: .5rem; padding-bottom: 1rem; border-bottom: 1px solid var(--admin-border); }
.link-fields { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1.5fr) minmax(6rem, .65fr); gap: .75rem; flex: 1 1 100%; min-width: 0; }
.link-fields .input-base { width: 100%; min-width: 0; min-height: 2.75rem; box-sizing: border-box; }
.link-actions { display: flex; margin-left: auto; }
.link-action { display: inline-flex; align-items: center; justify-content: center; width: 2.75rem; height: 2.75rem; color: var(--admin-muted); background: transparent; border: 0; border-radius: .375rem; cursor: pointer; }
.link-action:hover:not(:disabled) { color: var(--admin-fg); background: var(--admin-bg); }
.remove-link:hover:not(:disabled) { color: var(--admin-danger-text); }
.link-action:disabled { opacity: .35; cursor: default; }
.navigation-actions, .save-actions { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; }
.save-actions { margin-left: auto; }
.navigation-actions button { min-height: 2.75rem; }
@container navigation-settings (max-width: 30rem) {
  .link-fields { grid-template-columns: minmax(0, 1fr); }
  .save-actions { width: 100%; margin-left: 0; }
}
</style>
