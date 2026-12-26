import test from 'node:test'
import assert from 'node:assert/strict'
import requireCoverage from './require-coverage.mjs'

function coverage(totalLineCount) {
  return { type: 'test:coverage', data: { summary: { totals: { totalLineCount } } } }
}

test('coverage fails without a report or measured lines, even when every test passes', async t => {
  const previous = process.exitCode
  t.after(() => {
    process.exitCode = previous
  })
  for (const [events, expectedExit] of [
    [[], 1],
    [[coverage(0)], 1],
    [[coverage(1)], 0],
  ]) {
    process.exitCode = 0
    const messages = await Array.fromAsync(requireCoverage([{ type: 'test:pass' }, ...events]))
    assert.equal(process.exitCode, expectedExit)
    if (expectedExit) assert.match(messages.join(''), /No frontend TypeScript lines/)
    else assert.deepEqual(messages, [])
  }
})
