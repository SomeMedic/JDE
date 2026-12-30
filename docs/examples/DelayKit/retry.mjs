// The scheduler accepts milliseconds or null. See the Retry policy in contract.pdf.
export function delayMs({ retry_after_s }) {
  if (retry_after_s === null) return null
  return retry_after_s
}
