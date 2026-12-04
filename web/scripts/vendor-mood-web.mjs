#!/usr/bin/env node
// web/scripts/vendor-mood-web.mjs
//
// Vendor a tagged mood-web release into web/vendor and point package.json at
// it. Usage: node scripts/vendor-mood-web.mjs <mood-web package folder> <version>
// (normally run as `just vendor mood-web <version>`). mood-web lives in the
// domus monorepo as packages/mood-web.
//
// Refuses unless the folder is the mood-web package, its repository has a
// clean tree and HEAD carries the tag mood-web-v<version>, so the vendored
// tarball is exactly that release. It then packs the package (`just pack`),
// copies dist/pack/mood-web-<version>.tgz to
// web/vendor, removes older mood-web-*.tgz files there and rewrites the
// "mood-web" dependency. Run `just web lock` afterwards to refresh the lockfile.

import { copyFileSync, existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const webRoot = join(dirname(fileURLToPath(import.meta.url)), '..')
const [checkout, version] = process.argv.slice(2)
if (!checkout || !/^\d+\.\d+\.\d+$/.test(version ?? '')) {
  throw new Error('Usage: vendor-mood-web.mjs <mood-web package folder> <version such as 0.1.3>')
}

const source = resolve(webRoot, checkout)
const manifest = join(source, 'package.json')
if (!existsSync(manifest) || JSON.parse(readFileSync(manifest, 'utf8')).name !== 'mood-web') {
  throw new Error(`${source} is not the mood-web package; set MOOD_WEB_DIR`)
}
const git = (...args) => execFileSync('git', ['-C', source, ...args], { encoding: 'utf8' }).trim()
// The whole repository must be clean: the release tag names a commit of the
// whole workspace, including the root lockfile the package installs from.
if (git('status', '--porcelain')) throw new Error(`${git('rev-parse', '--show-toplevel')} has uncommitted changes`)
// One domus commit can carry several packages' release tags, and `git describe`
// prints only one of them.
const tag = `mood-web-v${version}`
const tags = git('tag', '--points-at', 'HEAD').split('\n').filter(Boolean)
if (!tags.includes(tag)) {
  throw new Error(`${source} is at ${tags.join(', ') || 'an untagged commit'}, not ${tag}; check out ${tag} first`)
}

execFileSync('just', ['pack'], { cwd: source, stdio: 'inherit' })

const name = `mood-web-${version}.tgz`
const vendorDir = join(webRoot, 'vendor')
for (const f of readdirSync(vendorDir)) {
  if (/^mood-web-.*\.tgz$/.test(f) && f !== name) rmSync(join(vendorDir, f))
}
copyFileSync(join(source, 'dist', 'pack', name), join(vendorDir, name))

const pkgPath = join(webRoot, 'package.json')
const pkg = JSON.parse(readFileSync(pkgPath, 'utf8'))
pkg.dependencies = Object.fromEntries(
  Object.entries({ ...pkg.dependencies, 'mood-web': `file:vendor/${name}` }).sort(([a], [b]) => (a < b ? -1 : 1)),
)
writeFileSync(pkgPath, JSON.stringify(pkg, null, 2) + '\n')
console.log(`Vendored mood-web ${version} into vendor/${name}. Run just web lock to update the lockfile.`)
