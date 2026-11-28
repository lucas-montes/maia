// The local backup archive (share sheet / "copy to server") must restore a
// new install exactly — the path for moving data to a renamed app, whose
// fresh package starts with an empty database.
import 'package:drift/native.dart';
import 'package:maia/src/database/app_database.dart';
import 'package:maia/src/sync/local_backup.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'backup_fixture.dart';

void main() {
  test('a full archive restores every table on a fresh install', () async {
    final old = AppDatabase.forTesting(NativeDatabase.memory());
    addTearDown(old.close);
    await seed(old, '/data/user/0/com.example.fitfat/app_flutter/a.m4a');
    await seedFinance(old, '/data/user/0/com.example.fitfat/app_flutter/r.jpg');
    final before = await snapshot(old);

    // Through the real encoder, as a file would travel.
    final bytes = encodeBackup(await dumpTables(old, allBackupEntities));
    final fresh = AppDatabase.forTesting(NativeDatabase.memory());
    addTearDown(fresh.close);
    await importJson(
      fresh,
      allBackupEntities,
      decodeBackupBytes(bytes),
      replace: true,
    );
    final after = await snapshot(fresh);

    final notInArchive = [
      for (final t in before.keys)
        if (before[t]!.isNotEmpty && !dumpedTables(bytes).contains(t)) t,
    ];
    final lost = diff(
      before,
      after,
      excluded: const {'exercise_catalog', 'ingredient_catalog'},
      ignoredColumns: const {},
    );
    // ignore: avoid_print
    print('not in archive: $notInArchive\nlost: ${lost.join('\n')}');
    expect(lost, isEmpty);
  });

  test(
    'settings travel with their types; the server connection does not',
    () async {
      SharedPreferences.setMockInitialValues({
        'settings_age': 41,
        'settings_body_fat_percent': 18.0,
        'settings_phase_cut_adjustment': -500.0,
        'settings_track_body_fat': true,
        'settings_gender': 'male',
        'settings_dashboard_order': ['calories', 'workouts'],
        'settings_sync_servers': '[{"id":"a","url":"http://x"}]',
        'settings_sync_active_id': 'a',
        'settings_remote_sync_api_key': 'secret',
        'active_workout_name': 'Push day',
        'sync_last_tasks': 123,
      });
      final old = await SharedPreferences.getInstance();
      final bytes = encodeBackup({settingsArchiveKey: dumpSettings(old)});

      // The new install already has a setting the backup does not know about,
      // and its own (rescanned) server connection.
      SharedPreferences.setMockInitialValues({
        'settings_locale': 'fr',
        'settings_sync_active_id': 'b',
      });
      final fresh = await SharedPreferences.getInstance();
      final restored = await restoreSettings(
        fresh,
        decodeBackupBytes(bytes)[settingsArchiveKey],
      );

      expect(restored, 6);
      expect(fresh.getInt('settings_age'), 41);
      expect(fresh.getDouble('settings_body_fat_percent'), 18.0);
      expect(fresh.getDouble('settings_phase_cut_adjustment'), -500.0);
      expect(fresh.getBool('settings_track_body_fat'), isTrue);
      expect(fresh.getString('settings_gender'), 'male');
      expect(fresh.getStringList('settings_dashboard_order'), [
        'calories',
        'workouts',
      ]);
      expect(
        fresh.getString('settings_locale'),
        isNull,
        reason: 'exact restore',
      );
      expect(fresh.getString('settings_sync_active_id'), 'b');
      expect(fresh.getString('settings_remote_sync_api_key'), isNull);
      expect(fresh.getString('active_workout_name'), isNull);
    },
  );

  test('an archive without settings leaves them alone', () async {
    SharedPreferences.setMockInitialValues({'settings_age': 30});
    final prefs = await SharedPreferences.getInstance();
    expect(await restoreSettings(prefs, null), 0);
    expect(prefs.getInt('settings_age'), 30);
  });
}

Set<String> dumpedTables(List<int> bytes) =>
    decodeBackupBytes(bytes).keys.toSet();
