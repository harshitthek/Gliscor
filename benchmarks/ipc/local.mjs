// Optional codec check with independent encoders. This never invokes Tauri.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { initial } from '../../frontend/model.ts'
import { equal, order } from './replay.ts'
import { codecs, decode } from './wire.ts'

const idle = { ...initial, status: 'Touchpad connected', layout: null, command_error: null }
const missing = { ...idle, live: true, volume: null, brightness: null, reading: true }
const zero = { ...missing, volume: 0, brightness: 0, muted: true, reading: false }
const cases = {
  idle: [idle],
  swipe: Array.from({ length: 15 }, (_, i) => ({
    ...idle,
    edge: 'left',
    volume: Math.min(100, 50 + i * 5),
    touches: [{ id: 3, x: 0.0625, y: (15 - i) / 16 }],
  })).concat([{ ...idle, volume: 100 }]),
  multi: [
    {
      ...idle,
      feedback: 'Second finger detected',
      touches: Array.from({ length: 5 }, (_, id) => ({ id, x: id / 8, y: 0.5 })),
    },
  ],
  calibration: [
    {
      ...idle,
      calibration: {
        side: 'left',
        message: null,
        samples: [0.875, 0.75].map(y => ({ x: 0.0625, y, travel: y - 0.125, min_width: 6 })),
      },
    },
  ],
  levels: [missing, zero, zero],
}

// Compare independent Python encoders with the TypeScript readers before timing.
const encoded = JSON.parse(
  execFileSync(
    'python',
    [
      '-B',
      '-c',
      `
import json, msgpack, sys
from google.protobuf.struct_pb2 import Struct
def pack(frame):
    proto = Struct()
    proto.update(frame)
    return dict(protobuf=proto.SerializeToString().hex(),
                msgpack=msgpack.packb(frame, use_bin_type=True).hex())
print(json.dumps({k: [pack(s) for s in v] for k, v in json.load(sys.stdin).items()}))
`,
    ],
    { input: JSON.stringify(cases), encoding: 'utf8' }
  )
)
const binary = hex => Uint8Array.from(Buffer.from(hex, 'hex')).buffer
const read = (codec, value) => (typeof value === 'string' ? JSON.parse(value) : decode(codec, value))
const bytes = value => (typeof value === 'string' ? Buffer.byteLength(value) : value.byteLength)

console.log('case,codec,bytes_per_poll,p50_batch_us_per_poll,p95_batch_us_per_poll')
for (const [name, frames] of Object.entries(cases)) {
  const batch = Array.from({ length: 48 }, (_, i) => {
    const index = i % frames.length
    const json = JSON.stringify(frames[index])
    const repeat = i > 0 && equal(frames[(i - 1) % frames.length], frames[index])
    const { msgpack, protobuf } = encoded[name][index]
    return { json, unchanged: repeat ? 'null' : json, msgpack: binary(msgpack), protobuf: binary(protobuf) }
  })
  const times = new Map()
  for (const codec of codecs) {
    times.set(codec, [])
    let last
    for (const [i, row] of batch.entries()) {
      last = read(codec, row[codec]) ?? last
      assert.ok(equal(last, frames[i % frames.length]), name + '/' + codec)
    }
  }
  for (let round = 0; round < 48; round++) {
    for (const codec of order(round)) {
      let last
      const start = performance.now()
      for (const row of batch) last = read(codec, row[codec]) ?? last
      const perPoll = ((performance.now() - start) * 1000) / batch.length
      assert.ok(equal(last, frames[47 % frames.length]))
      if (round >= 8) times.get(codec).push(perPoll)
    }
  }
  for (const [codec, results] of times) {
    results.sort((a, b) => a - b)
    const mean = batch.reduce((sum, row) => sum + bytes(row[codec]), 0) / batch.length
    const rank = p => results[Math.ceil(results.length * p) - 1].toFixed(2)
    console.log([name, codec, mean.toFixed(1), rank(0.5), rank(0.95)].join(','))
  }
}
