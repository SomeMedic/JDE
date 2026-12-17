import 'package:routes/transit.dart';

void main() {
  const cases = {-1: 0, 0: 0, 1: 130, 4: 220, 10: 400, 11: 400};
  for (final entry in cases.entries) {
    if (fare(entry.key) != entry.value) {
      throw StateError('Unexpected fare for ${entry.key} stops');
    }
  }
}
