export function fare(stops: number): number {
  return stops > 0 ? 100 + 30 * Math.min(stops, 10) : 0;
}
