import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import {
  defaultCursor,
  defaults,
  demoEdge,
  demoSwipe,
  proposeCalibration,
  resetEdge,
  swap,
  sameSettings,
  toggleLink,
  tune,
} from '../frontend/model.ts'

const swipes = JSON.parse(readFileSync(new URL('./swipes.json', import.meta.url), 'utf8'))
const samples = [
  { x: 0.06, y: 0.9, travel: 0.88, min_width: 6 },
  { x: 0.121, y: 0.2, travel: 0.36, min_width: 10 },
  { x: 0.08, y: 0.7, travel: 0.32, min_width: 6 },
]

test('legacy and reset hold rules compare equal, and each custom field dirties the draft', () => {
  const explicit = { ...defaults, cursor: structuredClone(defaultCursor) }
  assert.equal(defaults.hold, false)
  assert.deepEqual(defaultCursor, {
    left: { enabled: true, travel: 4, delay_ms: 0 },
    right: { enabled: true, travel: 4, delay_ms: 0 },
    horizontal: true,
  })
  assert.ok(sameSettings(defaults, explicit) && sameSettings(explicit, defaults))
  for (const side of ['left', 'right']) {
    for (const change of [{ enabled: false }, { travel: 0 }, { delay_ms: 500 }]) {
      const draft = structuredClone(explicit)
      Object.assign(draft.cursor[side], change)
      assert.equal(sameSettings(defaults, draft), false)
      assert.ok(sameSettings(draft, structuredClone(draft)))
    }
  }
  assert.equal(
    sameSettings(defaults, { ...defaults, cursor: { ...defaultCursor, horizontal: false } }),
    false
  )
})

test('swapping assignments, linking sensitivity and resetting an edge keep hold on the same side', () => {
  const cursor = {
    left: { enabled: true, travel: 0, delay_ms: 25 },
    right: { enabled: false, travel: 20, delay_ms: 500 },
    horizontal: false,
  }
  const settings = { ...defaults, hold: true, cursor: structuredClone(cursor) }
  const linked = toggleLink(swap(settings), 'left')
  const tuned = tune(linked, 'right', { sensitivity: 1 })
  assert.deepEqual(resetEdge(tuned, 'left').cursor, cursor)
})

test('calibration uses median travel, includes each start and replays all speeds in both directions', () => {
  for (const side of ['left', 'right']) {
    const session = { side, samples: samples.map(p => ({ ...p, x: side === 'left' ? p.x : 1 - p.x })) }
    for (const reverse of [false, true]) {
      const current = toggleLink(tune(defaults, side, { reverse }), side)
      for (const [i, points] of [12, 16, 22, 30, 40].entries()) {
        const { settings, travel, achievable } = proposeCalibration(current, session, points)
        assert.equal(travel, 0.36)
        assert.equal(achievable, points)
        assert.equal(settings[side].width, 13)
        assert.equal(settings[side].sensitivity, i + 1)
        assert.equal(settings.linked, false)
        const other = side === 'left' ? 'right' : 'left'
        assert.deepEqual(settings[other], current[other])
        for (const p of session.samples) assert.equal(demoEdge(p.x, settings), side)
        for (const sign of [1, -1]) {
          assert.equal(demoSwipe(50, settings[side])(travel * sign), 50 + (reverse ? -1 : 1) * sign * points)
        }
      }
    }
  }
})

test('calibration rounds the native f32 travel before choosing the nearest speed', () => {
  // 860 units on a pad with a 7963-unit Y range. Rust rounds the scaled
  // distance to 108000, so speed 5 would produce 12 points instead of 10.
  const current = tune(defaults, 'left', { sensitivity: 5 })
  const input = { side: 'left', samples: samples.map(s => ({ ...s, travel: 0.107999496 })) }
  const result = proposeCalibration(current, input, 9)
  assert.equal(result.travel, 0.108)
  assert.equal(result.settings.left.sensitivity, 4)
  assert.equal(result.achievable, 8)
  assert.equal(proposeCalibration(current, input, 12).achievable, 12)
})

test('calibration includes both 22% cutoffs and reports the nearest achievable change', () => {
  for (const [side, x, width] of [
    ['left', 0, 6],
    ['right', 1, 6],
    ['left', 0.22, 22],
    ['right', 0.78, 22],
  ]) {
    const input = { side, samples: samples.map(p => ({ ...p, x, travel: 0.4, min_width: 6 })) }
    const low = proposeCalibration(defaults, input, 10)
    assert.equal(low.settings[side].width, width)
    assert.equal(low.achievable, 12)
    assert.equal(proposeCalibration(defaults, input, 50).achievable, 44)
  }
})

test('one curved stroke can widen a strip without penalizing straight strokes', () => {
  for (const [side, x] of [
    ['left', 0.12],
    ['right', 0.88],
  ]) {
    const input = { side, samples: samples.map(p => ({ ...p, x, min_width: 10 })) }
    assert.equal(proposeCalibration(defaults, input, 10).settings[side].width, 12)
    input.samples[1].min_width = 13
    assert.equal(proposeCalibration(defaults, input, 10).settings[side].width, 13)
    for (const width of [undefined, null, 0, 5, 7.5, 23]) {
      input.samples[1].min_width = width
      assert.equal(proposeCalibration(defaults, input, 10), null)
    }
  }
})

test('calibration rejects incomplete, impossible and zero-length samples and invalid requests', () => {
  const propose = (samples, points = 10) => proposeCalibration(defaults, { side: 'left', samples }, points)
  for (const group of [[], samples.slice(1), [...samples, samples[0]]]) assert.equal(propose(group), null)
  for (const sample of [null, {}]) assert.equal(propose([sample, ...samples.slice(1)]), null)
  for (const p of [
    { travel: 0 },
    { travel: 0.09999 },
    { travel: 1.1 },
    { travel: NaN },
    { x: 0.22001 },
    { x: -0.01 },
    { y: Infinity },
  ]) {
    assert.equal(propose([{ ...samples[0], ...p }, ...samples.slice(1)]), null)
  }
  for (const points of [null, '', 0, 2.5, 51, NaN]) assert.equal(propose(samples, points), null)
})

test('resetting an edge keeps its action and the other edge intact', () => {
  const linked = toggleLink(
    tune(swap(defaults), 'right', { width: 19, sensitivity: 5, reverse: true }),
    'right'
  )
  assert.deepEqual(resetEdge(linked, 'left'), {
    ...linked,
    linked: false,
    left: { ...defaults.left, action: 'brightness' },
  })
  assert.equal(resetEdge(toggleLink(defaults, 'right'), 'right').linked, true)
})

for (const { name, level, path, expected } of swipes) {
  test(name, () => {
    for (const count of [1, 2, 3, 10, 50]) {
      const move = demoSwipe(level, defaults.left)
      let actual = level
      for (let j = 1; j < path.length; j++) {
        for (let i = 1; i <= count; i++) {
          const y = path[j - 1] + ((path[j] - path[j - 1]) * i) / count
          actual = move(path[0] - y)
        }
      }
      assert.equal(actual, expected, `${count} reports per segment`)
    }
  })
}

test('zones include the boundary and exclude the center', () => {
  for (const [pos, side] of [
    [0, 'left'],
    [0.12, 'left'],
    [0.13, null],
    [0.87, null],
    [0.88, 'right'],
    [1, 'right'],
  ]) {
    assert.equal(demoEdge(pos, defaults), side)
  }
  assert.equal(demoEdge(0, { ...defaults, left: { ...defaults.left, action: 'off' } }), null)
  assert.equal(demoEdge(0.16, tune(defaults, 'left', { width: 18 })), 'left')
  for (const x of [-1, 1.01, NaN, Infinity]) assert.equal(demoEdge(x, defaults), null)
})

test('all independent widths include their cutoffs and exclude adjacent center starts', () => {
  for (let left = 6; left <= 22; left++)
    for (let right = 6; right <= 22; right++) {
      const settings = tune(tune(defaults, 'left', { width: left }), 'right', { width: right })
      const lo = left / 100,
        hi = (100 - right) / 100
      for (const [side, x, outside] of [
        ['left', lo, lo + 0.0001],
        ['right', hi, hi - 0.0001],
      ]) {
        assert.equal(demoEdge(x, settings), side)
        assert.equal(demoEdge(outside, settings), null)
        assert.equal(demoEdge(x, { ...settings, [side]: { ...settings[side], action: 'off' } }), null)
      }
    }
})

test('uneven travel and repeated samples preserve the expected change at all five speeds', () => {
  for (const [index, points] of [12, 16, 22, 30, 40].entries()) {
    for (const reverse of [false, true]) {
      for (const sign of [-1, 1]) {
        const move = demoSwipe(50, { ...defaults.left, sensitivity: index + 1, reverse })
        for (const travel of [0.003, 0.04, 0.12, 0.12, 0.257]) move(sign * travel)
        const target = 50 + sign * points * (reverse ? -1 : 1)
        assert.equal(move(sign * 0.36), target)
        assert.equal(move(sign * 0.36), target)
        assert.equal(move(0), 50)
      }
    }
  }
})

test('swapping twice restores the mapping without changing tuning', () => {
  const s = tune(defaults, 'left', { width: 22, sensitivity: 1, reverse: true })
  assert.deepEqual(s.right, defaults.right)
  assert.deepEqual(swap(s).left, { ...s.left, action: 'brightness' })
  assert.deepEqual(swap(s).right, { ...s.right, action: 'volume' })
  assert.deepEqual(swap(swap(s)), s)
  assert.equal(demoSwipe(50, s.left)(0.36), 38)
  assert.equal(demoSwipe(50, s.right)(0.36), 72)
})

test('linking from either side copies tuning only and unlinking freezes the other side', () => {
  const s = tune(defaults, 'right', { width: 6, sensitivity: 5, reverse: true })
  for (const source of ['left', 'right']) {
    const linked = toggleLink(s, source)
    assert.equal(linked.linked, true)
    for (const side of ['left', 'right']) {
      assert.deepEqual(linked[side], { ...s[source], action: s[side].action })
    }
    const changed = tune(linked, source, { width: 17 })
    assert.equal(changed.left.width, 17)
    assert.equal(changed.right.width, 17)
    assert.equal(tune(toggleLink(changed, source), 'left', { width: 21 }).right.width, 17)
  }
})

test('disabled and duplicate actions survive linking and swapping', () => {
  for (const action of ['off', 'brightness']) {
    const s = { ...defaults, left: { ...defaults.left, action } }
    assert.equal(toggleLink(s, 'right').left.action, action)
    assert.deepEqual(swap(swap(s)), s)
  }
})

test('reverting any edited control clears unsaved changes', () => {
  assert.equal(sameSettings(defaults, swap(swap(defaults))), true)
  for (const side of ['left', 'right']) {
    for (const edit of [
      { action: 'off' },
      { width: 6 },
      { width: 22 },
      { sensitivity: 1 },
      { sensitivity: 5 },
      { reverse: true },
    ]) {
      assert.equal(sameSettings(defaults, { ...defaults, [side]: { ...defaults[side], ...edit } }), false)
    }
  }
  for (const field of [
    { linked: true },
    { indicator: false },
    { hold: true },
    { typing_ms: 350 },
    { startup: true },
    { remember_live: true },
  ]) {
    assert.equal(sameSettings(defaults, { ...defaults, ...field }), false)
  }
})

test('a fresh install starts with Windows integrations off except level feedback', () => {
  assert.equal(defaults.startup, false)
  assert.equal(defaults.remember_live, false)
  assert.equal(defaults.indicator, true)
  assert.equal(defaults.hold, false)
  assert.equal(defaults.typing_ms, 0)
})

test('preview travel respects direction, speed, dead zone and limits', () => {
  const demoLevel = (level, travel, settings) => demoSwipe(level, { ...defaults.left, ...settings })(travel)
  assert.equal(demoLevel(50, 0, defaults), 50)
  assert.equal(demoLevel(50, 0.03, defaults), 50)
  assert.equal(demoLevel(50, 0.1, defaults), 56)
  assert.equal(demoLevel(50, 0.1, { ...defaults, reverse: true }), 44)
  assert.equal(demoLevel(50, 0.1, { ...defaults, sensitivity: 5 }), 60)
  assert.equal(demoLevel(5, -1, defaults), 0)
  assert.equal(demoLevel(98, 1, defaults), 100)
})
