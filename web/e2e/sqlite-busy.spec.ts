// Specs seed a worker's database with the sqlite3 tool while the worker's
// server may be writing to the same file. runSqlite has to wait for that write
// to commit instead of failing at once with "database is locked". This spec
// needs no server or browser, so it uses Playwright's own `test`.
import { test, expect } from '@playwright/test'
import { spawn } from 'child_process'
import { existsSync, mkdtempSync, rmSync } from 'fs'
import { tmpdir } from 'os'
import { join } from 'path'
import { runSqlite } from './fixtures'

// Run by `node -e` with the database and a marker path as arguments: takes the
// write lock, creates the marker, and commits two seconds later.
const HOLD_WRITE_LOCK = `
const { DatabaseSync } = require('node:sqlite')
const { writeFileSync } = require('node:fs')
const [database, marker] = process.argv.slice(1)
const connection = new DatabaseSync(database)
connection.exec('BEGIN IMMEDIATE; INSERT INTO t VALUES (1);')
writeFileSync(marker, '')
setTimeout(() => { connection.exec('COMMIT'); connection.close() }, 2000)
`

test('runSqlite waits for a write in progress on another connection', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'sakka-sqlite-busy-'))
  try {
    const database = join(dir, 'test.sqlite')
    const locked = join(dir, 'locked')
    runSqlite(database, 'PRAGMA journal_mode = WAL; CREATE TABLE t (v INTEGER);')

    const holder = spawn(process.execPath, ['--no-warnings', '-e', HOLD_WRITE_LOCK, database, locked], { stdio: 'inherit' })
    const exited = new Promise<number | null>(resolve => holder.on('exit', resolve))
    await expect.poll(() => existsSync(locked), { intervals: [20] }).toBe(true)

    runSqlite(database, 'INSERT INTO t VALUES (2);')

    expect(await exited).toBe(0)
    expect(runSqlite(database, 'SELECT v FROM t ORDER BY v;').trim().split('\n')).toEqual(['1', '2'])
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})
