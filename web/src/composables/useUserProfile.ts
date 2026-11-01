import { ref, type Ref } from 'vue'
import { fetchUserProfile } from '@/api/client'
import type { UserProfileResponse } from '@/api/types'

/** Reactive fetch of one user's public profile by federation identity. */
export function useUserProfile(identity: Ref<string>) {
  const profile  = ref<UserProfileResponse | null>(null)
  const loading  = ref(false)
  const error    = ref<string | null>(null)
  const notFound = ref(false)

  async function refresh(): Promise<void> {
    if (!identity.value) return
    loading.value  = true
    error.value    = null
    notFound.value = false
    try {
      profile.value = await fetchUserProfile(identity.value)
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : 'Could not load profile. Reload the page to try again.'
      if (msg === 'not-found') {
        notFound.value = true
        profile.value  = null
      } else {
        error.value = msg
      }
    } finally {
      loading.value = false
    }
  }

  return { profile, loading, error, notFound, refresh }
}
