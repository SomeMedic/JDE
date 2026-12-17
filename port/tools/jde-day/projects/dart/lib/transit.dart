import 'dart:math';

int fare(int stops) => stops > 0 ? 100 + 30 * min(stops, 10) : 0;
