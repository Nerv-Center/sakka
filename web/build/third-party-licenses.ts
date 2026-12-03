/**
 * Writes third-party-licenses.txt into the build output: the licence text of
 * every npm package that has a module in the output chunks (the main build
 * and the worker builds), and every `/*!` comment of the project's own
 * bundled source (ported code keeps its notice there). The production build
 * removes licence comments, so without this file no notice of bundled code
 * reaches web/dist. It does not cover files copied into the output without
 * passing through Rollup, and it skips the project's own packages that
 * web/package.json takes from a directory. A module of a package whose
 * package.json cannot be read fails the build instead of being left out.
 */
import { readdirSync, readFileSync, realpathSync, statSync } from 'node:fs'
import { isAbsolute, join, relative, resolve } from 'node:path'
import type { Plugin } from 'vite'

const HEADER = 'Third-party code included in the sakka web frontend, with its licences.'
const RULE = '='.repeat(64)
const NO_LICENCE_FILE = 'No licence file in the package.'
const NODE_MODULES = /[\\/]node_modules[\\/]/
/**
 * Licence files: the word alone, with .md, .txt or .markdown, or with a `-`,
 * `.` or `_` suffix of letters and digits (LICENSE-MIT), but not code or data files.
 */
const LICENCE_FILE = /^(?:licen[cs]e|copying)(?:\.(?:md|txt|markdown)|[-._](?!(?:[cm]?js|[jt]sx?|map|json|css|html?|ya?ml|xml|wasm)$)[a-z0-9]+)?$/i
const NOTICE_FILE = /^notice(?:\.(?:md|txt))?$/i
/** Licence file names that come first when present, in this order. */
const PREFERRED = ['license', 'license.md', 'license.txt']
const DEPENDENCY_FIELDS = ['dependencies', 'devDependencies', 'optionalDependencies', 'peerDependencies'] as const
const SOURCE_NOTICE = /\/\*![\s\S]*?\*\//g
/**
 * Files whose `/*!` comments are notices, judged by the extension after the
 * query is removed, so a stylesheet imported with `?raw` counts; wasm does not.
 */
const SOURCE_FILE = /\.(?:[cm]?js|tsx?|vue|css)$/

type Manifest = { name?: unknown, version?: unknown, license?: unknown, licenses?: unknown, [field: string]: unknown }

/** The package.json in the directory; throws when it is missing, unreadable, not JSON or not an object. A byte order mark is accepted. */
function readManifest(dir: string): Manifest {
  const manifest: unknown = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8').replace(/^\uFEFF/, ''))
  if (typeof manifest !== 'object' || manifest === null || Array.isArray(manifest)) throw new Error('package.json is not an object')
  return manifest
}

/** What the path is, or undefined when it does not exist. */
const kindOf = (path: string): 'file' | 'directory' | undefined => {
  try {
    const stats = statSync(path)
    return stats.isFile() ? 'file' : stats.isDirectory() ? 'directory' : undefined
  } catch {
    return undefined
  }
}

const resolved = (path: string): string => {
  try {
    return realpathSync(path)
  } catch {
    return path
  }
}

/**
 * The module id as a path without its `?query`, symlinks resolved when the
 * file exists; undefined for virtual modules (`\0` prefix) and ids that are not absolute paths.
 */
function modulePath(id: string): string | undefined {
  const path = id.replace(/\?.*$/, '')
  return id.startsWith('\0') || !isAbsolute(path) ? undefined : resolved(path)
}

/** Names of the packages web/package.json takes from a directory with a `file:` spec; these are the project's own. */
function ownPackages(webDir: string): Set<string> {
  const names = new Set<string>()
  let manifest: Manifest
  try {
    manifest = readManifest(webDir)
  } catch {
    return names
  }
  for (const field of DEPENDENCY_FIELDS) {
    const dependencies = manifest[field]
    if (typeof dependencies !== 'object' || dependencies === null) continue
    for (const [name, spec] of Object.entries(dependencies)) {
      if (typeof spec === 'string' && spec.startsWith('file:') && kindOf(resolve(webDir, spec.slice('file:'.length))) === 'directory') names.add(name)
    }
  }
  return names
}

/** The package a path under node_modules belongs to: the directory after the last node_modules segment (two for a scope), and its name. */
function packageOf(path: string): { root: string, name: string } | undefined {
  const segments = path.split(/[\\/]/)
  const last = segments.lastIndexOf('node_modules')
  const first = segments[last + 1]
  const count = first?.startsWith('@') ? 2 : 1
  if (first === undefined || segments.length < last + 2 + count) return undefined
  return { root: segments.slice(0, last + 1 + count).join('/'), name: segments.slice(last + 1, last + 1 + count).join('/') }
}

function licenceField(manifest: Manifest): string {
  const { license, licenses } = manifest
  if (typeof license === 'string') return license
  if (typeof license === 'object' && license !== null && typeof (license as { type?: unknown }).type === 'string') return (license as { type: string }).type
  if (Array.isArray(licenses)) {
    const types = licenses.map(entry => (typeof entry === 'string' ? entry : (entry as { type?: unknown } | null)?.type)).filter((type): type is string => typeof type === 'string')
    if (types.length > 0) return types.join(' OR ')
  }
  return 'not stated'
}

const byText = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0)
const fileText = (path: string): string => readFileSync(path, 'utf8').replace(/\r\n?/g, '\n').trim()

const preferenceOf = (name: string): number => {
  const index = PREFERRED.indexOf(name.toLowerCase())
  return index === -1 ? PREFERRED.length : index
}

/**
 * The package's licence text: every licence file, LICENSE, LICENSE.md and
 * LICENSE.txt first and the rest sorted, or the line saying it has none; then
 * its NOTICE file text under a `NOTICE:` line when it has one.
 */
function licenceText(root: string): string {
  const files = readdirSync(root).filter(name => kindOf(join(root, name)) === 'file')
  const read = (names: string[]): string[] => names.map(name => fileText(join(root, name)))
  const licences = files.filter(name => LICENCE_FILE.test(name)).sort((a, b) => preferenceOf(a) - preferenceOf(b) || byText(a, b))
  const notices = files.filter(name => NOTICE_FILE.test(name)).sort(byText)
  return [
    ...(licences.length === 0 ? [NO_LICENCE_FILE] : read(licences)),
    ...(notices.length === 0 ? [] : [`NOTICE:\n${read(notices).join('\n\n')}`]),
  ].join('\n\n')
}

/** The comment without its `/*!` and `*` markers, and without the ` * ` that starts each line when every line has one. */
function noticeText(comment: string): string {
  const [first, ...rest] = comment.slice('/*!'.length, -'*/'.length).replace(/\r\n?/g, '\n').split('\n')
  const decorated = rest.filter(line => line.trim() !== '').every(line => /^\s*\*/.test(line))
  return [first, ...rest.map(line => (decorated ? line.replace(/^\s*\* ?/, '') : line))].map(line => line.trimEnd()).join('\n').trim()
}

/**
 * The notices file for these module ids: an entry per npm package, sorted by
 * name, then an entry per own source file with a `/*!` comment, sorted by path.
 * Virtual modules and ids that are not absolute paths are left out.
 * The text does not depend on the order of the ids, the date or the checkout path.
 * Throws, naming the module id, when a module of a package has no readable package.json for that package.
 */
export function thirdPartyNotices(moduleIds: Iterable<string>, webDir: string): string {
  const realWebDir = resolved(webDir)
  const own = ownPackages(realWebDir)
  const manifests = new Map<string, Manifest>()
  const packages = new Map<string, string>()
  const sources = new Set<string>()
  for (const id of moduleIds) {
    const path = modulePath(id)
    if (path === undefined) continue
    if (NODE_MODULES.test(path)) {
      const found = packageOf(path)
      if (found === undefined) throw new Error(`third-party-licenses: module ${id} is in node_modules but not in a package.`)
      if (own.has(found.name)) continue
      let manifest = manifests.get(found.root)
      if (manifest === undefined) {
        try {
          manifest = readManifest(found.root)
        } catch (cause) {
          throw new Error(`third-party-licenses: cannot read ${found.root}/package.json for module ${id}.`, { cause })
        }
        if (manifest.name !== found.name) throw new Error(`third-party-licenses: ${found.root}/package.json names "${String(manifest.name)}", not "${found.name}", for module ${id}.`)
        manifests.set(found.root, manifest)
      }
      const key = `${found.name} ${typeof manifest.version === 'string' ? manifest.version : 'unknown version'}`
      if (!packages.has(key)) packages.set(key, `${key}\nLicense: ${licenceField(manifest)}\n\n${licenceText(found.root)}`)
    } else if (SOURCE_FILE.test(path) && kindOf(path) === 'file') {
      sources.add(path)
    }
  }
  const notices = new Map<string, string>()
  for (const file of sources) {
    const comments = (readFileSync(file, 'utf8').match(SOURCE_NOTICE) ?? []).map(noticeText).filter(text => text !== '')
    if (comments.length > 0) notices.set(relative(realWebDir, file).split('\\').join('/'), comments.join('\n\n'))
  }
  const entries = [
    ...[...packages].sort(([a], [b]) => byText(a, b)).map(([, entry]) => entry),
    ...[...notices].sort(([a], [b]) => byText(a, b)).map(([path, text]) => `${path}\n\n${text}`),
  ]
  return [HEADER, ...entries.map(entry => `${RULE}\n${entry}`)].join('\n\n') + '\n'
}

const chunkModules = (bundle: Record<string, { type: string, modules?: object }>): string[] =>
  Object.values(bundle).flatMap(output => (output.type === 'chunk' && output.modules !== undefined ? Object.keys(output.modules) : []))

/**
 * The plugin that emits third-party-licenses.txt at the root of the build
 * output, and the worker plugins to register as `worker.plugins`. Vite bundles
 * a worker in its own Rollup build while the main build loads or transforms
 * the module that imports it, which finishes before the main build's
 * generateBundle, so the worker plugins have recorded their modules by then.
 */
export function thirdPartyLicenses(webDir: string): { plugin: Plugin, workerPlugins: () => Plugin[] } {
  const ids = new Set<string>()
  return {
    plugin: {
      name: 'third-party-licenses',
      apply: 'build',
      // Worker builds run inside the main build, after it has started.
      buildStart() {
        ids.clear()
      },
      generateBundle(_, bundle) {
        for (const id of chunkModules(bundle)) ids.add(id)
        this.emitFile({ type: 'asset', fileName: 'third-party-licenses.txt', source: thirdPartyNotices(ids, webDir) })
      },
    },
    workerPlugins: () => [{
      name: 'third-party-licenses-worker',
      generateBundle(_, bundle) {
        for (const id of chunkModules(bundle)) ids.add(id)
      },
    }],
  }
}
