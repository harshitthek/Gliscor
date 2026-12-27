import assert from 'node:assert/strict'
import test from 'node:test'
import { initial } from '../../frontend/model.ts'
import { equal, order, replay, verify } from './replay.ts'
import { codecs, decode } from './wire.ts'
import reference from './native/reference.json' with { type: 'json' }

const bytes = hex => Uint8Array.from(Buffer.from(hex, 'hex')).buffer
const levels = [
  { ...initial, brightness: null },
  { ...initial, brightness: 0 },
]

test('wire fixtures preserve zero, false, null, text, arrays and empty objects', () => {
  const expected = reference.frame
  const msg = bytes(reference.msgpack)
  const proto = bytes(reference.protobuf)
  for (const [codec, buffer] of [
    ['msgpack', msg],
    ['protobuf', proto],
  ]) {
    assert.ok(equal(decode(codec, buffer), expected))
    assert.throws(() => decode(codec, buffer.slice(0, -1)))
    assert.throws(() => decode(codec, expected))
  }
  assert.throws(() => decode('json', msg))
  assert.throws(() => decode('msgpack', bytes('8080')))
  assert.throws(() => decode('protobuf', bytes('0affffffff7f')))
})

test('rounds balance order, position and which codec ran immediately before each one', () => {
  const rounds = [0, 1, 2, 3].map(order)
  for (const i of [0, 2]) {
    assert.deepEqual([...order(i)].sort(), [...codecs].sort())
    assert.deepEqual(order(i + 1), order(i).reverse())
  }
  for (const i of codecs.keys()) assert.equal(new Set(rounds.map(r => r[i])).size, 4)
  const pairs = rounds.flatMap(r => r.slice(1).map((next, i) => r[i] + '/' + next))
  assert.equal(new Set(pairs).size, 12)
})

test('the unchanged control saves renders only when adjacent snapshots match', async () => {
  const frames = [levels[0], levels[0], levels[1], levels[1]]
  const renders = []
  const driver = {
    hidden: () => false,
    request: async i => (i % 2 ? null : frames[i]),
    render: f => renders.push(f.brightness),
    pause: async () => {},
  }
  const samples = await replay('unchanged', frames, 8, driver)
  verify('unchanged', frames, samples)
  assert.deepEqual(renders, [null, 0, null, 0])
  await assert.rejects(replay('unchanged', frames, 4, { ...driver, request: async () => null }), /first/)
  samples[2].frame = levels[0]
  assert.throws(() => verify('unchanged', frames, samples), /wrong snapshot/)
})

test('a replay cannot pass if it drops a field, swaps frames or misses a cancellation', async () => {
  assert.ok(!equal({ level: null }, {}))
  assert.ok(!equal({ level: 0 }, { level: null }))
  const frames = [
    { ...initial, edge: 'left' },
    { ...initial, feedback: 'Second finger detected' },
  ]
  const driver = {
    hidden: () => false,
    request: async i => frames[i],
    render: () => {},
    pause: async () => {},
  }
  await assert.rejects(replay('json', frames, 1, driver), /Incomplete/)
  const rows = await replay('json', frames, 2, driver)
  verify('json', frames, rows)
  assert.throws(() => verify('json', frames, [...rows].reverse()), /order/)
  rows[1].frame.feedback = null
  assert.throws(
    () =>
      verify(
        'json',
        [
          { ...initial, edge: 'left' },
          { ...initial, feedback: 'Second finger detected' },
        ],
        rows
      ),
    /wrong snapshot/
  )
})

test('a hidden window cannot start a poll or accept the last reply', async () => {
  for (const initiallyHidden of [true, false]) {
    let hidden = initiallyHidden
    let requests = 0
    const driver = {
      hidden: () => hidden,
      async request() {
        requests++
        hidden = true
        return initial
      },
      render: () => assert.fail('rendered a hidden sample'),
      pause: async () => {},
    }
    await assert.rejects(replay('json', [initial], 1, driver), /Window hidden/)
    assert.equal(requests, initiallyHidden ? 0 : 1)
  }
})

test('idle warm-up and each new block need one full frame even when every index is zero', async () => {
  for (const count of [1, 48, 48]) {
    let requests = 0
    const driver = {
      hidden: () => false,
      request: async i => {
        assert.equal(i, 0)
        return requests++ ? null : initial
      },
      render: () => {},
      pause: async () => {},
    }
    const rows = await replay('unchanged', [initial], count, driver)
    verify('unchanged', [initial], rows)
    assert.equal(rows.filter(row => row.skipped).length, count - 1)
    await assert.rejects(replay('unchanged', [initial], count, driver), /first snapshot/)
  }
})
