import { fare } from './transit.js';

for (const [stops, expected] of [[-1, 0], [0, 0], [1, 130], [4, 220], [10, 400], [11, 400]]) {
  if (fare(stops) !== expected) throw new Error(`Unexpected fare for ${stops} stops`);
}
