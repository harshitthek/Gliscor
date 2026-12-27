// Decode only the wire types emitted for the synthetic corpus. Never import
// this module into the desktop app or use it for untrusted files.
const utf8 = new TextDecoder('utf-8', { fatal: true })

class Reader {
  data: DataView
  pos = 0
  constructor(data: DataView) {
    this.data = data
  }
  get left() {
    return this.data.byteLength - this.pos
  }
  byte() {
    return this.data.getUint8(this.pos++)
  }
  take(n: number) {
    if (n > this.left) throw Error('Short field')
    const view = new DataView(this.data.buffer, this.data.byteOffset + this.pos, n)
    this.pos += n
    return view
  }
  text(n: number) {
    return utf8.decode(this.take(n))
  }
  end() {
    if (this.left) throw Error('Trailing bytes')
  }
  expect(tag: number) {
    if (this.byte() !== tag) throw Error('Unexpected field')
  }

  length() {
    let size = 0
    for (let shift = 0; shift < 28; shift += 7) {
      const b = this.byte()
      size |= (b & 127) << shift
      if (b < 128) return size
    }
    throw Error('Oversize length')
  }

  sub() {
    return new Reader(this.take(this.length()))
  }

  struct(): Record<string, unknown> {
    const result = Object.create(null)
    while (this.left) {
      this.expect(10)
      const entry = this.sub()
      entry.expect(10)
      const key = entry.text(entry.length())
      entry.expect(18)
      if (Object.hasOwn(result, key)) throw Error('Duplicate field')
      result[key] = entry.sub().value()
      entry.end()
    }
    return result
  }

  value(): unknown {
    let value: unknown
    switch (this.byte()) {
      case 8:
        this.expect(0)
        value = null
        break
      case 17:
        value = this.take(8).getFloat64(0, true)
        break
      case 26:
        value = this.text(this.length())
        break
      case 32: {
        const b = this.byte()
        if (b > 1) throw Error('Invalid boolean')
        value = Boolean(b)
        break
      }
      case 42:
        value = this.sub().struct()
        break
      case 50: {
        const list = this.sub()
        const items = []
        while (list.left) {
          list.expect(10)
          items.push(list.sub().value())
        }
        value = items
        break
      }
      default:
        throw Error('Unknown protobuf Value')
    }
    this.end()
    return value
  }

  unpack(): unknown {
    const tag = this.byte()
    if (tag <= 127) return tag
    if (tag === 0xc0) return null
    if (tag === 0xc2 || tag === 0xc3) return tag === 0xc3
    if (tag === 0xcc) return this.byte()
    if (tag === 0xcb) return this.take(8).getFloat64(0)
    if (tag === 0xd9) return this.text(this.byte())
    if (tag === 0xda) return this.text(this.take(2).getUint16(0))
    if ((tag & 0xe0) === 0xa0) return this.text(tag & 31)
    if ((tag & 0xf0) === 0x90 || tag === 0xdc) {
      const length = tag === 0xdc ? this.take(2).getUint16(0) : tag & 15
      return Array.from({ length }, () => this.unpack())
    }
    if ((tag & 0xf0) === 0x80 || tag === 0xde) {
      const length = tag === 0xde ? this.take(2).getUint16(0) : tag & 15
      const result = Object.create(null)
      for (let i = 0; i < length; i++) {
        const key = this.unpack()
        if (typeof key !== 'string' || Object.hasOwn(result, key)) throw Error('Invalid map key')
        result[key] = this.unpack()
      }
      return result
    }
    throw Error('Unsupported MessagePack tag')
  }
}

export const codecs = ['json', 'unchanged', 'msgpack', 'protobuf'] as const
export type Codec = (typeof codecs)[number]

export function decode(codec: Codec, payload: unknown): unknown {
  const binary = codec === 'msgpack' || codec === 'protobuf'
  if (!binary) {
    if (payload instanceof ArrayBuffer) throw Error('Expected JSON')
    return payload
  }
  if (!(payload instanceof ArrayBuffer)) throw Error('Expected binary response')
  const reader = new Reader(new DataView(payload))
  const value = codec === 'msgpack' ? reader.unpack() : reader.struct()
  reader.end()
  return value
}
