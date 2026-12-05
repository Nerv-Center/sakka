import { ref, computed, watch, type Ref } from 'vue'
import { toErrorMessage } from '@/utils/error'
import {
  listInvitations,
  listSpaceInvitations,
  revokeInvitation,
  revokeSpaceInvitation,
  purgeExpiredInvitations,
  listInvitationThemes,
  listSpaces,
} from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import type { InvitationsTranslate } from '@/composables/useInvitationsI18n'
import type { InvitationEntry, StatusCounts, InvitationTheme, SpaceInfo } from '@/api/types'

export type InvitationStatus = 'active' | 'used' | 'expired'

export function useInvitationCrud(t: InvitationsTranslate, scope: Ref<SpaceInfo | null> = ref(null)) {
  const allInvitations = ref<InvitationEntry[]>([])
  const counts = ref<StatusCounts>({ active: 0, used: 0, expired: 0 })
  const themes = ref<InvitationTheme[]>([])
  const error = ref('')

  /** The invitation shown in the details panel; the panel is closed while this is null. */
  const selectedInvitation = ref<InvitationEntry | null>(null)

  const activeTab = ref<'all' | InvitationStatus>('all')

  /** Space names by slug, for the Scope column at instance scope. */
  const spaceNames = ref(new Map<string, string>())

  // ── Data loading ──

  const { loading } = usePageLoad(async () => {
    const loadList = scope.value
      ? listSpaceInvitations(scope.value.slug)
      : listInvitations()
    // Without the names the Scope column shows slugs, so a failed lookup is not an error.
    const loadNames = scope.value ? Promise.resolve([]) : listSpaces().catch(() => [])
    const [invResp, themeList, spaces] = await Promise.all([loadList, listInvitationThemes(), loadNames])
    allInvitations.value = invResp.invitations
    counts.value = invResp.counts
    themes.value = themeList
    spaceNames.value = new Map(spaces.map(s => [s.slug, s.name]))
  }, error)

  // ── Tab filter ──

  const tabFiltered = computed(() => {
    const now = Date.now() / 1000
    return allInvitations.value.filter(inv => {
      if (activeTab.value === 'active') return inv.use_count < inv.max_uses && inv.expires_at > now
      if (activeTab.value === 'used') return inv.use_count >= inv.max_uses
      if (activeTab.value === 'expired') return inv.expires_at <= now && inv.use_count < inv.max_uses
      return true
    })
  })

  // ── DataTable ──

  const columnLabels: Record<string, string> = {
    identity_value: 'recipient', role: 'role', scope_type: 'scope', status: 'status', use_count: 'uses', expires_at: 'expires',
  }
  const columns: ColumnDef[] = [
    { key: 'identity_value', label: '', sortable: true },
    { key: 'role', label: '', sortable: true },
    { key: 'scope_type', label: '', sortable: true },
    { key: 'status', label: '', sortable: false },
    { key: 'use_count', label: '', sortable: true },
    { key: 'expires_at', label: '', sortable: true },
    { key: '_actions', label: '', sortable: false },
  ]

  const table = useDataTable<InvitationEntry>({
    rows: tabFiltered,
    columns,
    keyFn: r => r.token_hash,
    searchFields: ['identity_value', 'email', 'token_hash', 'role', 'scope_type', 'scope_value'],
    defaultSort: { column: 'expires_at', direction: 'desc' },
    pageSize: 50,
  })

  /** The visible columns with their headers in the UI language. */
  const labelledColumns = computed(() => table.visibleColumns.value.map(column => ({
    ...column,
    label: columnLabels[column.key] ? t(`columns.${columnLabels[column.key]}`) : '',
  })))

  // Reset page when tab changes
  watch(activeTab, () => table.goToPage(0))

  // ── Details panel ──

  function selectInvitation(inv: InvitationEntry) {
    selectedInvitation.value = inv
  }

  function closeDetails() {
    selectedInvitation.value = null
  }

  // ── CRUD operations ──

  async function handleRevoke(tokenHash: string) {
    error.value = ''
    try {
      if (scope.value) await revokeSpaceInvitation(scope.value.slug, tokenHash)
      else await revokeInvitation(tokenHash)
      allInvitations.value = allInvitations.value.filter(i => i.token_hash !== tokenHash)
      counts.value = { ...counts.value, active: Math.max(0, counts.value.active - 1) }
      if (selectedInvitation.value?.token_hash === tokenHash) closeDetails()
    } catch (e: unknown) {
      error.value = toErrorMessage(e, t('errors.revoke'))
    }
  }

  async function handlePurge() {
    error.value = ''
    try {
      await purgeExpiredInvitations()
      const resp = scope.value ? await listSpaceInvitations(scope.value.slug) : await listInvitations()
      allInvitations.value = resp.invitations
      counts.value = resp.counts
    } catch (e: unknown) {
      error.value = toErrorMessage(e, t('errors.purge'))
    }
  }

  // ── Status helpers ──

  function isActive(inv: InvitationEntry) {
    return inv.use_count < inv.max_uses && inv.expires_at * 1000 > Date.now()
  }

  function statusVariant(inv: InvitationEntry): string {
    if (inv.use_count >= inv.max_uses) return 'published'
    if (inv.expires_at * 1000 <= Date.now()) return 'unlisted'
    return 'indigo'
  }

  function status(inv: InvitationEntry): InvitationStatus {
    if (inv.use_count >= inv.max_uses) return 'used'
    if (inv.expires_at * 1000 <= Date.now()) return 'expired'
    return 'active'
  }

  function statusLabel(inv: InvitationEntry): string {
    return t(`status.${status(inv)}`)
  }

  /** What the invitation gives access to: the whole site, or a space by name followed by the rest of its path. */
  function scopeLabel(inv: InvitationEntry): string {
    if (inv.scope_type === 'site') return t('scopeLabel.site')
    if (!inv.scope_value) {
      if (inv.scope_type === 'space') return t('scopeLabel.space')
      if (inv.scope_type === 'category') return t('scopeLabel.category')
      if (inv.scope_type === 'post') return t('scopeLabel.post')
      return inv.scope_type
    }
    const [slug = '', ...rest] = inv.scope_value.split('/')
    const name = scope.value?.slug === slug ? scope.value.name : spaceNames.value.get(slug) ?? slug
    return rest.length ? t('scopePath', { space: name, path: rest.join('/') }) : name
  }

  return {
    // Data
    allInvitations,
    counts,
    themes,
    error,
    loading,
    scope,
    // Panel state
    selectedInvitation,
    activeTab,
    // DataTable
    table,
    columns: labelledColumns,
    // Details panel
    selectInvitation,
    closeDetails,
    // CRUD
    handleRevoke,
    handlePurge,
    // Helpers
    isActive,
    statusVariant,
    statusLabel,
    scopeLabel,
  }
}
