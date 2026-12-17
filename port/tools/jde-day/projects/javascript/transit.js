/** @param {number} stops */
export function fare(stops) {
  return stops > 0 ? 100 + 30 * Math.min(stops, 10) : 0;
}
