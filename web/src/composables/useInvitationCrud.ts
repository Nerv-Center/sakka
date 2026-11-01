import { ref, computed, watch, type Ref } from 'vue'
import { toErrorMessage } from '@/utils/error'
import {
  listInvitations,
  listSpaceInvitations,
  revokeInvitation,
  revokeSpaceInvitation,
  purgeExpiredInvitations,
  listInvitationThemes,
} from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useDataTable, type ColumnDef } from '@/composables/useDataTable'
import type { InvitationEntry, StatusCounts, InvitationTheme, SpaceInfo } from '@/api/types'

export function useInvitationCrud(scope: Ref<SpaceInfo | null> = ref(null)) {
  const allInvitations = ref<InvitationEntry[]>([])
  const counts = ref<StatusCounts>({ active: 0, used: 0, expired: 0 })
  const themes = ref<InvitationTheme[]>([])
  const error = ref('')

  const showCreate = ref(true)
  const selectedInvitation = ref<InvitationEntry | null>(null)

  /** Right panel mode: 'create' form or 'detail' view */
  const panelMode = ref<'create' | 'detail'>('create')

  const activeTab = ref<'all' | 'active' | 'used' | 'expired'>('all')

  // ── Data loading ──

  const { loading } = usePageLoad(async () => {
    const loadList = scope.value
      ? listSpaceInvitations(scope.value.slug)
      : listInvitations()
    const [invResp, themeList] = await Promise.all([loadList, listInvitationThemes()])
    allInvitations.value = invResp.invitations
    counts.value = invResp.counts
    themes.value = themeList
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

  const columns: ColumnDef[] = [
    { key: 'identity_value', label: 'Recipient', sortable: true },
    { key: 'role', label: 'Role', sortable: true },
    { key: 'scope_type', label: 'Access', sortable: true },
    { key: 'status', label: 'Status', sortable: false },
    { key: 'use_count', label: 'Uses', sortable: true },
    { key: 'expires_at', label: 'Expires', sortable: true },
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

  // Reset page when tab changes
  watch(activeTab, () => table.goToPage(0))

  // ── Panel navigation ──

  function selectInvitation(inv: InvitationEntry, onSelect?: () => void) {
    selectedInvitation.value = inv
    onSelect?.()
    panelMode.value = 'detail'
    showCreate.value = true
  }

  function backToCreate() {
    selectedInvitation.value = null
    panelMode.value = 'create'
  }

  // ── CRUD operations ──

  async function handleRevoke(tokenHash: string) {
    error.value = ''
    try {
      if (scope.value) await revokeSpaceInvitation(scope.value.slug, tokenHash)
      else await revokeInvitation(tokenHash)
      allInvitations.value = allInvitations.value.filter(i => i.token_hash !== tokenHash)
      counts.value = { ...counts.value, active: Math.max(0, counts.value.active - 1) }
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Could not revoke invitation. Try again.')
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
      error.value = toErrorMessage(e, 'Could not purge. Try again.')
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

  function statusLabel(inv: InvitationEntry): string {
    if (inv.use_count >= inv.max_uses) return 'used'
    if (inv.expires_at * 1000 <= Date.now()) return 'expired'
    return 'active'
  }

  // ── Formatters ──

  function formatRelative(ts: number) {
    const diff = ts * 1000 - Date.now()
    if (diff < 0) return 'expired'
    const days = Math.floor(diff / 86400000)
    const hours = Math.floor((diff % 86400000) / 3600000)
    if (days > 0) return `${days}d ${hours}h`
    return `${hours}h`
  }

  function formatDate(ts: number) {
    return new Date(ts * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' })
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
    showCreate,
    selectedInvitation,
    panelMode,
    activeTab,
    // DataTable
    table,
    // Navigation
    selectInvitation,
    backToCreate,
    // CRUD
    handleRevoke,
    handlePurge,
    // Helpers
    isActive,
    statusVariant,
    statusLabel,
    formatRelative,
    formatDate,
  }
}
