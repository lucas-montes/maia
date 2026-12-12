import 'package:flutter_test/flutter_test.dart';
import 'package:maia/src/models/activity_level.dart';
import 'package:maia/src/models/gender.dart';
import 'package:maia/src/settings/providers/settings.dart';
import 'package:maia/src/sync/profile_push.dart';
import 'package:maia/src/sync/sync_all.dart';

void main() {
  test('the profile carries the values TDEE is worked out from', () {
    const s = SettingsState(
      age: 34,
      gender: Gender.male,
      activityLevel: ActivityLevel.veryActive,
      trackBodyFat: true,
      bodyFatPercent: 18.5,
    );
    expect(profilePayload(s, ageSetAt: 1000, now: 9000), {
      'profile': {
        'age': 34,
        'ageSetAt': 1000,
        'sex': 'male',
        'bodyFatPercent': 18.5,
        'trackBodyFat': true,
        'activityLevel': 'veryActive',
      },
    });
  });

  test('an age without its date starts now, and nothing set goes as null', () {
    expect(
      (profilePayload(
            const SettingsState(age: 40),
            ageSetAt: null,
            now: 9000,
          )['profile']
          as Map)['ageSetAt'],
      9000,
    );
    expect(profilePayload(const SettingsState(), ageSetAt: 1000, now: 9000), {
      'profile': {
        'age': null,
        'ageSetAt': null,
        'sex': null,
        'bodyFatPercent': null,
        'trackBodyFat': false,
        'activityLevel': null,
      },
    });
  });

  test('the profile is pushed, never pulled', () {
    expect(syncOrder, contains('Profile'));
    expect(syncPushOnly, contains('Profile'));
    expect(syncEntityType('Profile'), 'profile');
  });
}
