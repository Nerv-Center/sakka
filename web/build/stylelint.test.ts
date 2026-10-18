// @vitest-environment node
import { afterEach, describe, expect, it } from 'vitest'
import { mkdtemp, mkdir, readFile, rm, writeFile } from 'node:fs/promises'
import { createHash } from 'node:crypto'
import { tmpdir } from 'node:os'
import { basename, resolve } from 'node:path'
import stylelint from 'stylelint'

const configFile = resolve('stylelint.config.mjs')
const directories: string[] = []
afterEach(async () => {
  await Promise.all(directories.splice(0).map(path => rm(path, { recursive: true, force: true })))
})

async function fixture() {
  const directory = await mkdtemp(resolve(tmpdir(), 'sakka-css-lint-'))
  directories.push(directory)
  return directory
}
async function rules(code: string) {
  const result = await stylelint.lint({ code, configFile })
  return result.results.flatMap(item => item.warnings.map(warning => warning.rule))
}

describe('CSS lint compatibility', () => {
  it('uses the unmodified upstream archive without running its contributor installer', async () => {
    const manifest = JSON.parse(await readFile('package.json', 'utf8'))
    const archive = 'vendor/stylelint-e84551ceb60a293edc4532d1c7c4baaf17983542.tgz'
    // A git-hosted URL invokes prepare (and an unlocked nested npm install).
    // A local archive uses the ordinary package installation path instead.
    expect(manifest.devDependencies.stylelint).toBe(`file:${archive}`)
    expect(manifest.pnpm.onlyBuiltDependencies.some((name: string) => name.startsWith('stylelint'))).toBe(false)
    const digest = createHash('sha512').update(await readFile(archive)).digest('base64')
    expect(digest).toBe('iYB2SPAOcwDDFw/zNsk7/CQu8yr4dlz9a3exhz5j7/eWf64uRWGrN86ffE5GzEehgSD/lR9jyHeHQ+Cw/Au4ng==')
  })

  it('allows four declarations and flags five on one line', async () => {
    expect(await rules('.card { color: red; margin: 0; padding: 0; display: block; }')).toEqual([])
    expect((await rules('.card { color: red; margin: 0; padding: 0; display: block; border: 0; }'))
      .some(rule => rule.endsWith('declaration-block-single-line-max-declarations'))).toBe(true)
  })
  it.each([
    ['.Bad { color: red; }', 'selector-class-pattern'],
    ['.card { display: banana; }', 'declaration-property-value-no-unknown'],
    ['.card { color: rgba(0, 0, 0, 0.5); }', 'color-function-alias-notation'],
    ['.card { color: rgb(0 0 0 / 0.5); }', 'alpha-value-notation'],
    ['.card { -webkit-transform: none; }', 'property-no-vendor-prefix'],
  ])('retains %s detection', async (code, rule) => {
    expect(await rules(code)).toContain(rule)
  })
  it('rejects invalid math and preserves permitted vendor fallbacks', async () => {
    expect(await rules('.card { top: calc(1px + 2); }')).not.toEqual([])
    expect(await rules('.card--open { -webkit-backdrop-filter: blur(4px); backdrop-filter: blur(4px); }')).toEqual([])
  })
  it('selects nested CSS files and respects exclusions', async () => {
    const cwd = await fixture()
    await mkdir(resolve(cwd, 'nested'))
    await writeFile(resolve(cwd, 'nested/keep.css'), '.card { color: red; }')
    await writeFile(resolve(cwd, 'nested/skip.css'), '.Bad { color: red; }')
    const result = await stylelint.lint({ cwd, files: ['nested/**/*.css', '!nested/skip.css'], configFile })
    expect(result.errored).toBe(false)
    expect(result.results.map(item => basename(item.source!))).toEqual(['keep.css'])
  })
  it('lints an explicit filename containing glob metacharacters', async () => {
    const cwd = await fixture()
    const file = resolve(cwd, 'frame[wide].css')
    await writeFile(file, '.Bad { color: red; }')
    const result = await stylelint.lint({ cwd, files: file, configFile })
    expect(result.results).toHaveLength(1)
    expect(result.results[0]!.warnings.map(item => item.rule)).toContain('selector-class-pattern')
  })
  it('handles deeply nested brace patterns without exhausting the stack', async () => {
    const cwd = await fixture()
    const pattern = '{'.repeat(4900) + 'a,b' + '}'.repeat(4900)
    await expect(stylelint.lint({ cwd, files: pattern, allowEmptyInput: true, configFile }))
      .resolves.toMatchObject({ errored: false })
    // This exercises stack safety, not a five-second performance budget on a
    // shared CI runner. Keep the adversarial input and a bounded deadline.
  }, 30_000)
})
