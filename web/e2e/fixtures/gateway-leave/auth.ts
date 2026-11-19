import { ref } from 'vue'
const guards: (() => Promise<boolean>)[] = []
/** Runs the leave checks a sign-out runs, and returns their answers. */
export async function logout() { const results: boolean[] = []; for (const guard of [...guards]) results.push(await guard()); return results }
export function useAuth() {
  return { user: ref({ id: 7, username: 'lea', display_name: 'Lea' }),
    onBeforeLogout(guard: () => Promise<boolean>) { guards.push(guard); return () => { guards.splice(guards.indexOf(guard), 1) } } }
}
