<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  getSpace, updateSpace, getSettings,
  listSpaces,
  listSpacePermissions, setSpacePermission, deleteSpacePermission,
  listUsers, getThemeAssignments,
  listGitRemotes,
} from '@/api/client'
import { listMediaBackends } from '@/api/media'
import type { SpaceInfo, PermissionEntry, UserEntry, GitRemoteInfo } from '@/api/types'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { reportUnsavedWork } from '@/utils/unsaved-work'
import { useSpaceCategories } from '@/composables/useSpaceCategories'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import SpaceCategoriesSection from '@/components/SpaceCategoriesSection.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import { resolveLicense } from '@/editor/resolveLicense'
import { toErrorMessage } from '@/utils/error'
import { useI18n } from 'vue-i18n'
import { useRoleLabel } from '@/composables/useRoleLabel'
import EmptyState from '@/components/ui/EmptyState.vue'
import ConfirmChoice from '@/components/ui/ConfirmChoice.vue'
import { useOperator } from '@/composables/useOperator'
import { useSpaceMadePublic } from '@/composables/useSpaceMadePublic'
import type { ConfirmRequest } from '@/composables/useSettingCommit'

const { t } = useI18n()
const roleLabel = useRoleLabel()
const route = useRoute()
const router = useRouter()
const slug = route.params.slug as string

const space = ref<SpaceInfo | null>(null)
const themes = ref<string[]>([])
const defaultTheme = ref('vanilla-base')
const instanceLicense = ref('')
const { saving, saveStatus, error, save } = useSaveState()

const spaceName = ref('')
const spaceDescription = ref('')
const spaceTheme = ref('')
const spaceType = ref('blog')
// Presentation (layout, cover, card display) moved to the space Settings tab
// in the shell (kanri PresentationSection) — this console keeps infra only.
const spaceVisibility = ref('public')
const spaceDefaultVisibility = ref('')
const spaceDefaultLicense = ref('')
const spaceBackendName = ref('')
const availableBackends = ref<string[]>([])
const s3Backends = ref<string[]>([])
// The storage of an upload into a space without its own, by the space's visibility. Null when it is unavailable.
const uploadBackend = ref<string | null>(null)
const privateUploadBackend = ref<string | null>(null)
const spaceGitRemote = ref('')
const gitRemotes = ref<GitRemoteInfo[]>([])
// The theme is assigned on the Themes page.
const formSettings = () => ({
  name: spaceName.value,
  description: spaceDescription.value,
  space_type: spaceType.value,
  visibility: spaceVisibility.value,
  default_visibility: spaceDefaultVisibility.value,
  default_license: spaceDefaultLicense.value,
  backend_name: spaceBackendName.value,
  git_remote: spaceGitRemote.value,
})
let savedSettings = formSettings()
// Picking Private takes S3 out of the storage field, so that a private space
// gets S3 only when somebody picks it there afterwards. This keeps what the
// field held, while that stands.
let storageBeforePrivate: string | null = null
let storagePickedSincePrivate = false

function handleVisibilityPicked() {
  storagePickedSincePrivate = false
  if (spaceVisibility.value !== 'private') {
    if (storageBeforePrivate !== null) spaceBackendName.value = storageBeforePrivate
    storageBeforePrivate = null
    return
  }
  // The confirmation can update the visibility baseline without reloading storage.
  if (space.value?.visibility !== 'private' && s3Backends.value.includes(spaceBackendName.value)) {
    storageBeforePrivate = spaceBackendName.value
    spaceBackendName.value = s3Backends.value.includes(savedSettings.backend_name)
      ? ''
      : savedSettings.backend_name
  }
}

function handleStoragePicked() {
  storagePickedSincePrivate = true
  storageBeforePrivate = null
}

function fillForm(data: SpaceInfo) {
  space.value = data
  spaceName.value = data.name
  spaceDescription.value = data.description ?? ''
  spaceType.value = data.space_type ?? 'blog'
  spaceVisibility.value = data.visibility ?? 'public'
  spaceDefaultVisibility.value = data.default_visibility ?? ''
  spaceDefaultLicense.value = data.default_license ?? ''
  spaceBackendName.value = data.backend_name ?? ''
  spaceGitRemote.value = data.git_remote ?? ''
  storageBeforePrivate = null
  storagePickedSincePrivate = false
  savedSettings = formSettings()
}
const { isDirty, takeSnapshot, editSnapshot } = useFormSnapshot(() => Object.values(formSettings()))
reportUnsavedWork(() => isDirty.value)

// Categories
const allSpaces = ref<SpaceInfo[]>([])
const spaceCategories = useSpaceCategories(slug)

// --- Permissions ---
const permissions = ref<PermissionEntry[]>([])
const allUsers = ref<UserEntry[]>([])
const newPermUserId = ref<number | null>(null)
const newPermRole = ref('editor')

async function loadPermissions() {
  try {
    const [perms, users] = await Promise.all([
      listSpacePermissions(slug),
      listUsers(),
    ])
    permissions.value = perms
    allUsers.value = users
  } catch { /* non-critical */ }
}

const availableUsers = computed(() =>
  allUsers.value.filter(u => !permissions.value.some(p => p.user_id === u.id))
)

async function handleGrantPermission() {
  if (!newPermUserId.value) return
  try {
    const entry = await setSpacePermission(slug, newPermUserId.value, newPermRole.value)
    permissions.value.push(entry)
    newPermUserId.value = null
    newPermRole.value = 'editor'
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not grant permission. Try again.')
  }
}

async function handleRevokePermission(userId: number) {
  try {
    await deleteSpacePermission(slug, userId)
    permissions.value = permissions.value.filter(p => p.user_id !== userId)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not revoke permission. Try again.')
  }
}

function usernameForId(id: number): string {
  return allUsers.value.find(u => u.id === id)?.username ?? `User #${id}`
}

// Only operators may read the git remotes. For everybody else the page has no
// git section.
const { isOperator, refreshOperator } = useOperator()
async function loadGitRemotes(): Promise<GitRemoteInfo[]> {
  await refreshOperator()
  return isOperator.value ? listGitRemotes() : []
}

const { loading } = usePageLoad(async () => {
  const [spaceData, settings, spaces, backends, remotes] = await Promise.all([
    getSpace(slug),
    getSettings(),
    listSpaces(),
    listMediaBackends(),
    loadGitRemotes(),
    loadPermissions(),
    spaceCategories.loadCategories(),
    spaceCategories.deletions.load(),
  ])
  // Load theme assignment for this space
  const assigns = await getThemeAssignments()
  const spaceAssign = assigns.find(([s]: [string, string]) => s === `space.${slug}`)
  spaceTheme.value = spaceAssign ? spaceAssign[1] : ''
  availableBackends.value = backends.backends
  s3Backends.value = backends.s3_backends
  uploadBackend.value = backends.upload_backend
  privateUploadBackend.value = backends.private_upload_backend
  gitRemotes.value = remotes
  themes.value = settings.themes
  defaultTheme.value = settings.config.default_theme ?? 'vanilla-base'
  instanceLicense.value = resolveLicense(null, undefined, settings.config).name
  allSpaces.value = spaces
  fillForm(spaceData)
  takeSnapshot()
}, error)

const spaceTypeOptions = [
  { name: 'Blog', slug: 'blog' },
  { name: 'Wiki', slug: 'wiki' },
  { name: 'Notes', slug: 'notes' },
]

const themeEditorUrl = computed(() => {
  const theme = spaceTheme.value || defaultTheme.value
  return `/themes/${theme}`
})

function storageLabel(name: string): string {
  return s3Backends.value.includes(name) ? t('settings.mediaSettings.migration.s3Name', { name }) : name
}
const defaultStorageLabel = computed(() => {
  const name = spaceVisibility.value === 'private' ? privateUploadBackend.value : uploadBackend.value
  return name === null
    ? t('pages.spaceEditorPage.backendOptionSiteDefaultUnnamed')
    : t('pages.spaceEditorPage.backendOptionSiteDefault', { value: storageLabel(name) })
})
const backendOptions = computed(() => [
  { name: defaultStorageLabel.value, slug: '' },
  ...availableBackends.value.map(b => ({ name: storageLabel(b), slug: b })),
])

const spaceMadePublic = useSpaceMadePublic()
/** What a save that takes the space out of private asks first. */
const publicQuestion = ref<ConfirmRequest | null>(null)
const makeFilesPublic = ref(false)
/** Says how many files stayed private when the space was made public with them. */
const filesLeft = ref('')

async function handleSave() {
  filesLeft.value = ''
  if (spaceVisibility.value !== savedSettings.visibility && spaceVisibility.value !== 'private') {
    saving.value = true
    error.value = ''
    try {
      publicQuestion.value = await spaceMadePublic.question(slug, spaceVisibility.value)
    } catch (e: unknown) {
      error.value = toErrorMessage(e)
      return
    } finally {
      saving.value = false
    }
    makeFilesPublic.value = false
    if (publicQuestion.value) {
      takeOverPrivate()
      return
    }
  }
  await saveSpace()
}

/** The question found the space private, also when it was not yet as the page
 *  loaded. Every other visibility is a change from here on. */
function takeOverPrivate() {
  savedSettings.visibility = 'private'
  const field = Object.keys(savedSettings).indexOf('visibility')
  editSnapshot((value, index) => index === field ? 'private' : value)
}

async function handleConfirmPublic() {
  publicQuestion.value = null
  await saveSpace(makeFilesPublic.value)
}

function saveSpace(withFiles = false) {
  return save(async () => {
    // Presentation fields (layout, cover, card display) are intentionally
    // absent — they are edited in the space Settings tab and an infra save
    // here must not clobber them. A setting is sent only when it was changed
    // here, so that a change made elsewhere stays. An empty text clears it.
    const settings = formSettings()
    const changed = new Set((Object.keys(settings) as (keyof typeof settings)[])
      .filter(key => settings[key] !== savedSettings[key]))
    // The server takes a remote storage off a space made private and logs it,
    // unless the save names one. So a storage picked here is named, also when
    // it is the saved one, and the removal of S3 is left to the server.
    if (settings.visibility === 'private' && space.value?.visibility !== 'private') {
      if (storagePickedSincePrivate) changed.add('backend_name')
      else if (storageBeforePrivate !== null) changed.delete('backend_name')
    }
    const data = Object.fromEntries([...changed].map(key => [key, settings[key]]))
    const saved = await (withFiles ? updateSpace(slug, data, { makeFilesPublic: true }) : updateSpace(slug, data))
    filesLeft.value = spaceMadePublic.filesLeft(saved.private_files)
    fillForm(saved)
    takeSnapshot()
  })
}

</script>

<template>
  <PageHeader :title="loading ? t('pages.spaceEditorPage.loading') : spaceName || slug">
    <template #actions>
      <button
        class="text-sm text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-admin-accent-soft transition-colors"
        @click="router.push('/spaces')"
      >
        <div class="i-carbon-arrow-left text-base"></div>
        {{ t('pages.spaceEditorPage.backToSpaces') }}
      </button>
      <button class="btn-primary" :disabled="loading || !isDirty || saving" @click="handleSave">
        {{ saving ? t('pages.spaceEditorPage.saving') : t('pages.spaceEditorPage.save') }}
      </button>
      <span v-if="saveStatus === 'saved'" class="text-sm text-admin-success-text">{{ t('pages.spaceEditorPage.saved') }}</span>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-admin-muted py-12 text-center">{{ t('pages.spaceEditorPage.loadingSpace') }}</div>

    <ErrorBanner v-else-if="!space" class="max-w-xl" :message="error" :dismissible="false" />
    <template v-else>
      <div class="max-w-xl space-y-4">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
        <ErrorBanner v-if="filesLeft" tone="warning" :message="filesLeft" @dismiss="filesLeft = ''" />

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionInfo') }}</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelName') }}</label>
              <input
                v-model="spaceName"
                type="text"
                class="input-base"
              >
            </div>
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelDescription') }}</label>
              <input
                v-model="spaceDescription"
                type="text"
                :placeholder="t('pages.spaceEditorPage.placeholderDescription')"
                class="input-base"
              >
            </div>
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelType') }}</label>
              <SearchSelect v-model="spaceType" :options="spaceTypeOptions" :placeholder="t('pages.spaceEditorPage.placeholderSelectType')" :clearable="false" :searchable="false" />
            </div>
          </div>
        </SectionCard>

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionVisibility') }}</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelSpaceVisibility') }}</label>
              <select
                v-model="spaceVisibility"
                :disabled="saving"
                @change="handleVisibilityPicked"
                class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
              >
                <option value="public">{{ t('pages.spaceEditorPage.visibilityPublic') }}</option>
                <option value="unlisted">{{ t('pages.spaceEditorPage.visibilityUnlisted') }}</option>
                <option value="private">{{ t('pages.spaceEditorPage.visibilityPrivate') }}</option>
              </select>
              <p v-if="spaceVisibility === 'private'" class="text-xs text-admin-warning-text mt-1">
                {{ t('pages.spaceEditorPage.privateWarning') }}
              </p>
            </div>
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelDefaultPostVisibility') }}</label>
              <select
                v-model="spaceDefaultVisibility"
                class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
              >
                <option value="">{{ t('pages.spaceEditorPage.defaultVisibilityPublic') }}</option>
                <option value="unlisted">{{ t('pages.spaceEditorPage.defaultVisibilityUnlisted') }}</option>
              </select>
            </div>
          </div>
        </SectionCard>

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionLicense') }}</h3>
          <div>
            <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelDefaultLicense') }}</label>
            <LicensePicker v-model="spaceDefaultLicense" size="small" :placeholder="t('pages.spaceEditorPage.placeholderSiteDefault', { value: instanceLicense })" />
          </div>
        </SectionCard>

        <SectionCard v-if="availableBackends.length > 1">
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionMedia') }}</h3>
          <div>
            <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelStorageBackend') }}</label>
            <SearchSelect v-model="spaceBackendName" @update:model-value="handleStoragePicked" :options="backendOptions" :placeholder="defaultStorageLabel" :clearable="false" pinned="" />
            <p v-if="spaceVisibility === 'private' && s3Backends.includes(spaceBackendName)" class="text-xs text-admin-warning-text mt-1">
              {{ t('pages.spaceEditorPage.privateToS3Warning') }}
            </p>
          </div>
        </SectionCard>

        <SectionCard v-if="gitRemotes.length">
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionGitRemote') }}</h3>
          <div>
            <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelPushContentTo') }}</label>
            <select v-model="spaceGitRemote" class="input-base">
              <option value="">{{ t('pages.spaceEditorPage.gitRemoteNone') }}</option>
              <option v-for="r in gitRemotes" :key="r.codename" :value="r.codename">
                {{ r.codename }}
              </option>
            </select>
          </div>
        </SectionCard>

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionAppearance') }}</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelTheme') }}</label>
              <div class="flex items-center gap-2">
                <span class="text-sm">{{ spaceTheme || defaultTheme }}</span>
                <router-link :to="themeEditorUrl" class="text-xs text-admin-accent hover:text-admin-accent">{{ t('pages.spaceEditorPage.edit') }}</router-link>
                <router-link to="/themes" class="text-xs text-admin-muted hover:text-admin-fg">{{ t('pages.spaceEditorPage.assign') }}</router-link>
              </div>
            </div>
            <p class="text-xs text-admin-muted">
              <router-link :to="`/s/${slug}/settings`" class="text-admin-accent hover:text-admin-accent">{{ t('pages.spaceEditorPage.settingsTab') }}</router-link>
            </p>
            <div class="flex items-center gap-2 pt-1">
              <button
                class="text-sm text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer px-0 flex items-center gap-1"
                @click="router.push(themeEditorUrl)"
              >
                {{ t('pages.spaceEditorPage.editTheme') }}
                <div class="i-carbon-arrow-right text-sm"></div>
              </button>
            </div>
          </div>
        </SectionCard>

        <SpaceCategoriesSection :slug="slug" :spaces="allSpaces" :list="spaceCategories" />

        <!-- Permissions -->
        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionPermissions') }}</h3>
          <!-- Grant form -->
          <div class="flex gap-2 mb-3">
            <select v-model.number="newPermUserId" class="flex-1 text-sm border border-admin-border rounded-md px-2 py-1 bg-admin-surface">
              <option :value="null" disabled>{{ t('pages.spaceEditorPage.selectUser') }}</option>
              <option v-for="u in availableUsers" :key="u.id" :value="u.id">{{ u.username }}</option>
            </select>
            <select v-model="newPermRole" class="text-sm border border-admin-border rounded-md px-2 py-1 bg-admin-surface">
              <option value="editor">{{ t('pages.spaceEditorPage.roleEditor') }}</option>
              <option value="author">{{ t('pages.spaceEditorPage.roleAuthor') }}</option>
            </select>
            <button
              class="px-2 py-1 text-xs bg-admin-accent-soft text-admin-accent-text rounded-md hover:bg-admin-accent-soft border border-admin-accent"
              :disabled="!newPermUserId"
              @click="handleGrantPermission"
            >{{ t('pages.spaceEditorPage.grant') }}</button>
          </div>

          <!-- Permission list -->
          <EmptyState v-if="permissions.length === 0" compact>{{ t('pages.spaceEditorPage.noPermissions') }}</EmptyState>
          <div v-else class="space-y-1">
            <div
              v-for="perm in permissions"
              :key="perm.user_id"
              class="flex items-center gap-2 px-2 py-1 bg-admin-surface rounded text-sm group"
            >
              <span class="font-medium text-admin-fg">{{ usernameForId(perm.user_id) }}</span>
              <span class="text-xs text-admin-muted">{{ roleLabel(perm.role) }}</span>
              <button
                class="ml-auto text-admin-muted hover:text-admin-danger-text opacity-0 group-hover:opacity-100 text-xs"
                @click="handleRevokePermission(perm.user_id)"
              >{{ t('pages.spaceEditorPage.revoke') }}</button>
            </div>
          </div>
        </SectionCard>
      </div>
    </template>
  </div>

  <ConfirmModal
    v-if="publicQuestion"
    :title="publicQuestion.title"
    :details="publicQuestion.details"
    :confirm-label="publicQuestion.confirmLabel"
    variant="primary"
    @confirm="handleConfirmPublic"
    @cancel="publicQuestion = null"
  >
    <template v-if="publicQuestion.choice" #content>
      <ConfirmChoice v-model="makeFilesPublic" v-bind="publicQuestion.choice" />
    </template>
  </ConfirmModal>

</template>
