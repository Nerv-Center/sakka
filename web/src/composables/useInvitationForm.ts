import { ref, type Ref } from 'vue'
import { toErrorMessage } from '@/utils/error'
import type { InvitationsTranslate } from '@/composables/useInvitationsI18n'
import { createInvitation, createSpaceInvitation, updateInvitation, listInvitations, listSpaceInvitations } from '@/api/client'
import type {
  InvitationEntry,
  StatusCounts,
  CreateInvitationResponse,
  CreateInvitationPayload,
  InvitationTheme,
  SpaceInfo,
} from '@/api/types'

export interface InvitationFormDeps {
  allInvitations: Ref<InvitationEntry[]>
  counts: Ref<StatusCounts>
  themes: Ref<InvitationTheme[]>
  selectedInvitation: Ref<InvitationEntry | null>
  /** Shown with the create form. */
  createError: Ref<string>
  /** Shown with the invitation being edited. */
  editError: Ref<string>
  scope: Ref<SpaceInfo | null>
  t: InvitationsTranslate
}

export function useInvitationForm(deps: InvitationFormDeps) {
  const { allInvitations, counts, selectedInvitation, createError, editError, scope, t } = deps

  // ── Create form fields ──
  const formType = ref<'url' | 'email' | 'oauth'>('url')
  const formIdentityValue = ref('')
  const formRole = ref('user')
  const formScopeType = ref('site')
  const formScopeValue = ref('')
  const formMaxUses = ref(1)
  const formTheme = ref('')
  const formMessage = ref('')
  const showAdvanced = ref(false)

  const creating = ref(false)
  const created = ref<CreateInvitationResponse & { url: string } | null>(null)

  /** URLs for recently created invitations (keyed by token_hash). These only
   *  exist in memory for the current session -- the raw token is never stored. */
  const createdUrls = new Map<string, string>()

  // ── Edit mode state ──
  const editing = ref(false)
  const editForm = ref({ role: '', scope_type: '', scope_value: '', max_uses: 1, theme: '', message: '' })
  const editSaving = ref(false)

  function resetForm() {
    formType.value = 'url'
    formIdentityValue.value = ''
    formRole.value = 'user'
    formScopeType.value = 'site'
    formScopeValue.value = ''
    formMaxUses.value = 1
    formTheme.value = ''
    formMessage.value = ''
    showAdvanced.value = false
    created.value = null
  }

  async function handleCreate() {
    createError.value = ''
    creating.value = true
    created.value = null
    try {
      const payload: CreateInvitationPayload = {
        role: formRole.value,
        max_uses: formMaxUses.value,
      }
      if (scope.value) {
        // Space scope: the server forces scope_value to the path, but send it
        // anyway for clarity; never send scope_type other than 'space'.
        payload.scope_type = 'space'
        payload.scope_value = scope.value.slug
      } else {
        payload.scope_type = formScopeType.value
        if (formScopeType.value !== 'site' && formScopeValue.value.trim()) {
          payload.scope_value = formScopeValue.value.trim()
        }
      }
      if (formType.value === 'email') {
        payload.identity_type = 'email'
        payload.identity_value = formIdentityValue.value.trim()
        payload.email = formIdentityValue.value.trim()
      } else if (formType.value === 'oauth') {
        payload.identity_type = 'oauth'
        payload.identity_value = formIdentityValue.value.trim()
      }
      if (formTheme.value) payload.theme = formTheme.value
      if (formMessage.value.trim()) payload.message = formMessage.value.trim()

      const resp = scope.value
        ? await createSpaceInvitation(scope.value.slug, payload)
        : await createInvitation(payload)
      const url = `${window.location.origin}/invite/${encodeURIComponent(resp.token)}`
      created.value = { ...resp, url }
      createdUrls.set(resp.token_hash, url)

      const listResp = scope.value
        ? await listSpaceInvitations(scope.value.slug)
        : await listInvitations()
      allInvitations.value = listResp.invitations
      counts.value = listResp.counts
    } catch (e: unknown) {
      createError.value = toErrorMessage(e, t('errors.create'))
    } finally {
      creating.value = false
    }
  }

  function startEdit() {
    if (!selectedInvitation.value) return
    const inv = selectedInvitation.value
    editForm.value = {
      role: inv.role,
      scope_type: inv.scope_type,
      scope_value: inv.scope_value ?? '',
      max_uses: inv.max_uses,
      theme: inv.theme ?? '',
      message: inv.message ?? '',
    }
    editing.value = true
  }

  function cancelEdit() {
    editing.value = false
  }

  async function saveEdit() {
    if (!selectedInvitation.value) return
    editError.value = ''
    editSaving.value = true
    try {
      const f = editForm.value
      const updated = await updateInvitation(selectedInvitation.value.token_hash, {
        role: f.role,
        scope_type: f.scope_type,
        scope_value: f.scope_value || undefined,
        max_uses: f.max_uses,
        theme: f.theme || undefined,
        message: f.message || undefined,
      })
      // Update in the list
      const idx = allInvitations.value.findIndex(i => i.token_hash === updated.token_hash)
      if (idx !== -1) allInvitations.value[idx] = updated
      selectedInvitation.value = updated
      editing.value = false
    } catch (e: unknown) {
      editError.value = toErrorMessage(e, t('errors.update'))
    } finally {
      editSaving.value = false
    }
  }

  function copyUrl() {
    if (created.value) navigator.clipboard.writeText(created.value.url)
  }

  return {
    // Create form
    formType,
    formIdentityValue,
    formRole,
    formScopeType,
    formScopeValue,
    formMaxUses,
    formTheme,
    formMessage,
    showAdvanced,
    creating,
    created,
    createdUrls,
    resetForm,
    handleCreate,
    copyUrl,
    // Edit form
    editing,
    editForm,
    editSaving,
    startEdit,
    cancelEdit,
    saveEdit,
  }
}
