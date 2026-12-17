import { strictEqual } from 'node:assert';
import { test } from 'node:test';
import { fare } from './transit.js';

for (const [stops, expected] of [[-1, 0], [0, 0], [1, 130], [4, 220], [10, 400], [11, 400]]) {
  test(`fare for ${stops} stops`, () => strictEqual(fare(stops), expected));
}
