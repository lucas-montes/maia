// End-to-end check of the phone's server backup: fill every table a phone
// owns with fully populated rows, run the real "Sync now" push against a live
// server, then pull into a brand-new phone and diff the two databases.
//
// Needs a throwaway server (it writes to it):
//
//   MAIA_E2E_URL=http://127.0.0.1:3939 MAIA_E2E_KEY=<api key> \
//     flutter test test/e2e/backup_round_trip_test.dart
//
// Skipped when MAIA_E2E_URL is unset, so the normal suite never needs one.
import 'dart:convert';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:maia/src/database/app_database.dart';
import 'package:maia/src/database/database_provider.dart';
import 'package:maia/src/settings/providers/settings.dart';
import 'package:maia/src/settings/providers/sync_api_keys.dart';
import 'package:maia/src/sync/personal_pull_service.dart';
import 'package:maia/src/sync/sync_all.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'backup_fixture.dart';

final _url = Platform.environment['MAIA_E2E_URL'];
final _key = Platform.environment['MAIA_E2E_KEY'] ?? 'fitfat-sync-key';

/// One simulated phone: its own database, prefs and provider container.
final class Phone {
  Phone._(this.db, this.container);

  final AppDatabase db;
  final ProviderContainer container;
  WidgetRef? ref;

  static Future<Phone> boot() async {
    SharedPreferences.setMockInitialValues({
      'settings_sync_servers': jsonEncode([
        {'id': 'e2e', 'url': _url, 'label': 'e2e', 'apiKey': _key},
      ]),
      'settings_sync_active_id': 'e2e',
    });
    FlutterSecureStorage.setMockInitialValues({'sync_api_key_e2e': _key});
    final prefs = await SharedPreferences.getInstance();
    final db = AppDatabase.forTesting(NativeDatabase.memory());
    final c = ProviderContainer(
      overrides: [databaseProvider.overrideWithValue(db)],
    );
    c.read(syncApiKeysProvider.notifier).set(await SyncKeyStore.load(prefs));
    c.read(sharedPreferencesHolderProvider.notifier).set(prefs);
    return Phone._(db, c);
  }

  /// Mounts a widget only to borrow a real [WidgetRef] for the sync code.
  Future<void> mount(WidgetTester tester) async {
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: Consumer(
          builder: (context, r, _) {
            ref = r;
            return const SizedBox();
          },
        ),
      ),
    );
  }
}

void main() {
  testWidgets(
    'everything a phone owns survives push -> server -> pull on a new phone',
    (tester) async {
      // The test binding answers every request with a fake 400; this test
      // talks to a real server.
      HttpOverrides.global = null;
      final tmp = Directory.systemTemp.createTempSync('maia-e2e');
      addTearDown(() => tmp.deleteSync(recursive: true));
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(
            const MethodChannel('plugins.flutter.io/path_provider'),
            (call) async => tmp.path,
          );
      final audio = File('${tmp.path}/e2e-na1.m4a')
        ..writeAsBytesSync(List.generate(2048, (i) => i % 251));

      // Phone A: seed, snapshot, "Sync now".
      final a = (await tester.runAsync(Phone.boot))!;
      addTearDown(a.container.dispose);
      await tester.runAsync(() => seed(a.db, audio.path));
      final seeded = (await tester.runAsync(() => snapshot(a.db)))!;
      await a.mount(tester);
      final outcome = (await tester.runAsync(() => syncEverything(a.ref!)))!;
      expect(
        outcome.pushFailedEntity,
        isNull,
        reason: 'push failed: ${outcome.pushError}',
      );
      final afterSync = (await tester.runAsync(() => snapshot(a.db)))!;

      // Phone B: brand new, pulls everything (pull half of "Sync now").
      final b = (await tester.runAsync(Phone.boot))!;
      addTearDown(b.container.dispose);
      await b.mount(tester);
      final pullFailures = <String>[];
      await tester.runAsync(() async {
        for (final entity in syncPullOrder) {
          if (syncPushOnly.contains(entity)) continue;
          final res = await pullDataType(b.ref!, syncEntityType(entity));
          if (!res.ok) pullFailures.add('$entity: ${res.error}');
        }
        if (!await importRelatedExercises(b.ref!)) {
          pullFailures.add('related exercises');
        }
      });
      final restored = (await tester.runAsync(() => snapshot(b.db)))!;

      final selfChanges = diff(seeded, afterSync);
      final lost = diff(seeded, restored);
      final untested = [
        for (final t in seeded.keys)
          if (!notPushedByDesign.contains(t) && seeded[t]!.isEmpty) t,
      ];

      // ignore: avoid_print
      print(
        [
          '== pull failures (${pullFailures.length})',
          ...pullFailures,
          '== phone A changed by its own sync (${selfChanges.length})',
          ...selfChanges,
          '== lost or altered on a restored phone (${lost.length})',
          ...lost,
          '== tables with no seed rows: $untested',
        ].join('\n'),
      );

      expect(pullFailures, isEmpty);
      expect(untested, isEmpty);
      expect(lost, isEmpty);
    },
    skip: _url == null,
    timeout: const Timeout(Duration(minutes: 3)),
  );
}
