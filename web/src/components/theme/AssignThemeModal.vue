<script setup lang="ts">
// Assign a theme to scopes (login, invitation and each space). The homepage
// theme is set in Settings, Appearance only. Self-contained: loads the
// space list + current assignments, toggles them, and emits `changed` so the
// opener can refetch. Unchecked scopes use the site default theme.
import { reactive, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  listSpaces, getThemeAssignments, setThemeAssignment, deleteThemeAssignment, getSettings,
} from '@/api/client'
import type { SpaceInfo } from '@/api/types'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import { toErrorMessage } from '@/utils/error'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'

const { t } = useI18n()

const props = defineProps<{ theme: string }>()
const emit = defineEmits<{ close: []; changed: [] }>()

const spaces = ref<SpaceInfo[]>([])
const assignments = ref<[string, string][]>([])
// The site default theme (Settings, Appearance), which unassigned scopes use.
const siteDefault = ref('vanilla-base')
const error = ref('')
const status = ref<'loading' | 'ready' | 'failed'>('loading')

async function load() {
  try {
    let settings
    [spaces.value, assignments.value, settings] = await Promise.all([listSpaces(), getThemeAssignments(), getSettings()])
    siteDefault.value = settings.config.default_theme ?? 'vanilla-base'
    status.value = 'ready'
  } catch (e: unknown) {
    status.value = 'failed'
    error.value = toErrorMessage(e, 'Could not load spaces. Reload the page to try again.')
  }
}
load()

function isAssigned(scope: string, theme = props.theme): boolean {
  return assignments.value.some(([s, x]) => s === scope && x === theme)
}
function isChecked(scope: string): boolean {
  return choices.get(scope) ?? isAssigned(scope)
}
function currentThemeFor(scope: string): string {
  const match = assignments.value.find(([s]) => s === scope)
  return match ? match[1] : siteDefault.value
}

// The newest choice of each row whose request runs. The box shows it, while the
// row's colour and theme name show what is saved.
const choices = reactive(new Map<string, boolean>())
// The row whose save failed last; the error stays until that row is saved again.
let failedScope = ''
// Set while a close waits for the running saves.
const closing = ref(false)

/** Save a row's choice, one request at a time, until the newest one is saved. */
async function save(scope: string, event: Event) {
  const box = event.target as HTMLInputElement
  const running = choices.has(scope)
  choices.set(scope, box.checked)
  if (running) return
  // The prop can change while the request runs.
  const theme = props.theme
  if (scope === failedScope) error.value = ''
  try {
    while (choices.get(scope) !== isAssigned(scope, theme)) {
      const assign = choices.get(scope)!
      if (assign) await setThemeAssignment(scope, theme)
      else await deleteThemeAssignment(scope)
      const others = assignments.value.filter(([s]) => s !== scope)
      assignments.value = assign ? [...others, [scope, theme]] : others
      emit('changed')
    }
  } catch (e: unknown) {
    closing.value = false
    failedScope = scope
    error.value = toErrorMessage(e, 'Could not update assignment. Try again.')
  }
  choices.delete(scope)
  // When the saved value did not change, Vue would leave the box as clicked.
  box.checked = isAssigned(scope, theme)
  if (closing.value && choices.size === 0) emit('close')
}

/** Close once every running save is done: the opener hears of a change only
 *  while the dialog is there, and a failure must stay visible. */
function requestClose() {
  if (choices.size > 0) closing.value = true
  else emit('close')
}
</script>

<template>
  <BaseModal :title="t('theme.assignThemeModal.title', { theme })" width="440px" @close="requestClose">
    <div class="px-5 py-4">
      <ErrorBanner v-if="error" role="alert" :message="error" :dismissible="status !== 'failed'" @dismiss="error = ''" />
      <LoadingPlaceholder v-if="status === 'loading'" />
      <template v-if="status === 'ready'">
        <!-- Login -->
        <label
          class="assign-row"
          :class="isAssigned('login') ? 'assign-row-active' : ''"
        >
          <input type="checkbox" :checked="isChecked('login')" class="accent-admin-accent" @change="save('login', $event)">
          <span class="flex-1 min-w-0">
            <span class="block text-sm font-medium">{{ t('theme.assignThemeModal.login') }}</span>
          </span>
          <span class="assign-current">{{ currentThemeFor('login') }}</span>
        </label>

        <!-- Invitation -->
        <label
          class="assign-row"
          :class="isAssigned('invitation') ? 'assign-row-active' : ''"
        >
          <input type="checkbox" :checked="isChecked('invitation')" class="accent-admin-accent" @change="save('invitation', $event)">
          <span class="flex-1 min-w-0">
            <span class="block text-sm font-medium">{{ t('theme.assignThemeModal.invitation') }}</span>
          </span>
          <span class="assign-current">{{ currentThemeFor('invitation') }}</span>
        </label>

        <div class="text-[10px] text-admin-muted uppercase tracking-wider mt-3 mb-1.5 px-1">{{ t('theme.assignThemeModal.spacesHeading') }}</div>

        <template v-for="sp in spaces" :key="sp.slug">
          <label
            class="assign-row"
            :class="isAssigned(`space.${sp.slug}`) ? 'assign-row-active' : ''"
          >
            <input type="checkbox" :checked="isChecked(`space.${sp.slug}`)" class="accent-admin-accent" @change="save(`space.${sp.slug}`, $event)">
            <span class="flex-1 min-w-0">
              <span class="block text-sm font-medium">{{ sp.name || sp.slug }}</span>
              <span class="block text-[10px] text-admin-muted">{{ sp.space_type || 'blog' }}</span>
            </span>
            <span class="assign-current">{{ currentThemeFor(`space.${sp.slug}`) }}</span>
          </label>
        </template>

        <EmptyState v-if="spaces.length === 0" compact>{{ t('theme.assignThemeModal.noSpaces') }}</EmptyState>
      </template>
    </div>
    <template #footer>
      <button class="btn-secondary" @click="requestClose">{{ closing ? t('theme.assignThemeModal.saving') : t('theme.assignThemeModal.done') }}</button>
    </template>
  </BaseModal>
</template>

<style scoped>
.assign-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.5rem 0.625rem;
  border-radius: 0.375rem;
  cursor: pointer;
  transition: all 0.15s;
  border: 1px solid transparent;
}
.assign-row:hover { background: var(--admin-bg); }
.assign-row-active { background: var(--admin-accent-soft); border-color: var(--admin-accent); }
.assign-current {
  font-size: 0.625rem;
  color: var(--admin-muted);
  font-family: ui-monospace, monospace;
  /* A long name wraps instead of covering the row's own name. */
  flex: 0 1 auto;
  max-width: 50%;
  overflow-wrap: anywhere;
  text-align: right;
}
</style>
