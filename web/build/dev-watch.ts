import path from 'node:path'
import type { WatchOptions } from 'vite'

/** Directories of web/ that the dev server never serves. */
const UNSERVED_DIRECTORIES = ['dist', 'e2e', 'scripts', 'test', 'vendor', 'test-results', 'playwright-report']
const TEST_FILE = /\.test\.[cm]?[jt]sx?$/
const POLL_INTERVAL_MS = 1000

/** True for the unserved directories of `webDir`, everything in them, and the tests under src/. */
function unserved(webDir: string, file: string): boolean {
  const relative = path.relative(webDir, file)
  if (relative === '' || relative.startsWith('..') || path.isAbsolute(relative)) return false
  const top = relative.split(path.sep)[0]
  return UNSERVED_DIRECTORIES.includes(top) || (top === 'src' && TEST_FILE.test(relative))
}

/**
 * The dev server's file watching: polling in the dev container (SAKKA_VITE_POLL
 * set), Vite's default elsewhere.
 *
 * The container sees the Windows checkout over WSL's /mnt mount, where inotify
 * reports no edits made on Windows, so Vite has to poll. Every polled file costs
 * a stat over that mount each round, so the files the dev server never serves
 * are left out.
 */
export function devWatch(webDir: string, env: Record<string, string | undefined> = process.env): WatchOptions | undefined {
  if (!env.SAKKA_VITE_POLL) return undefined
  return { usePolling: true, interval: POLL_INTERVAL_MS, ignored: [(file: string) => unserved(webDir, file)] }
}
