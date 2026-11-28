import 'package:flutter_timezone/flutter_timezone.dart';
import 'package:timezone/data/latest_all.dart' as tzdata;
import 'package:timezone/timezone.dart' as tz;

bool _databaseLoaded = false;
bool _localSet = false;

/// Loads the IANA timezone database and pins the device's local zone, so
/// `tz.local` (a `late` field in the timezone package) is set before any
/// `zonedSchedule`. Every scheduler calls this itself: startup only warms it
/// up when reminders already exist, so the first reminder ever saved would
/// otherwise hit a LateInitializationError.
///
/// The database loads once. The local zone is re-read when [refresh] is true
/// (app resume, in case the device moved zones). Falls back to UTC when the
/// platform can't name the zone.
Future<void> ensureTimeZone({bool refresh = false}) async {
  if (!_databaseLoaded) {
    tzdata.initializeTimeZones();
    _databaseLoaded = true;
  }
  if (_localSet && !refresh) return;
  try {
    tz.setLocalLocation(
      tz.getLocation((await FlutterTimezone.getLocalTimezone()).identifier),
    );
  } catch (_) {
    tz.setLocalLocation(tz.getLocation('UTC'));
  }
  _localSet = true;
}
