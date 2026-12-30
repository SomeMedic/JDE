import test from 'node:test'
import assert from 'node:assert/strict'
import { delayMs } from './retry.mjs'

test('wait two seconds before the next request', () => {
  assert.equal(delayMs({ retry_after_s: 2 }), 2000)
})

test('zero means retry immediately', () => {
  assert.equal(delayMs({ retry_after_s: 0 }), 0)
})

test('null stops retries', () => {
  assert.equal(delayMs({ retry_after_s: null }), null)
})
