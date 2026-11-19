import { ref } from 'vue'
const guards: (() => Promise<boolean>)[] = [], hooks: (() => void | Promise<void>)[] = []
/** Runs the leave checks a sign-out runs, then its logout steps when every check agreed, and returns the answers. */
export async function logout() {
  const results: boolean[] = []
  for (const guard of [...guards]) results.push(await guard())
  if (results.every(Boolean)) for (const hook of [...hooks]) await hook()
  return results
}
export function useAuth() {
  return { user: ref({ id: 7, username: 'lea', display_name: 'Lea' }),
    onBeforeLogout(guard: () => Promise<boolean>) { guards.push(guard); return () => { guards.splice(guards.indexOf(guard), 1) } },
    onLogout(hook: () => void | Promise<void>) { hooks.push(hook); return () => { hooks.splice(hooks.indexOf(hook), 1) } } }
}
