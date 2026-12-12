import '../settings/providers/settings.dart';

/// The body profile the phone pushes to `POST /profile`: the self-reported
/// half of what BMR and TDEE are worked out from (weight and height travel
/// with body metrics). The server works them out the same way, so the desktop
/// shows the phone's figures. Unset values go as null.
///
/// [ageSetAt] is when the age was entered; an age entered before that was
/// recorded gets [now], and the caller keeps it so it stays put.
Map<String, Object?> profilePayload(
  SettingsState s, {
  required int? ageSetAt,
  required int now,
}) => {
  'profile': {
    'age': s.age,
    'ageSetAt': s.age == null ? null : (ageSetAt ?? now),
    'sex': s.gender?.name,
    'bodyFatPercent': s.bodyFatPercent,
    'trackBodyFat': s.trackBodyFat,
    'activityLevel': s.activityLevel?.name,
  },
};
