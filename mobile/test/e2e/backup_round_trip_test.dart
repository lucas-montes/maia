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

import 'package:drift/drift.dart' hide isNull, isNotNull;
import 'package:drift/native.dart';
import 'package:fitfat/src/database/app_database.dart';
import 'package:fitfat/src/database/database_provider.dart';
import 'package:fitfat/src/settings/providers/settings.dart';
import 'package:fitfat/src/settings/providers/sync_api_keys.dart';
import 'package:fitfat/src/sync/personal_pull_service.dart';
import 'package:fitfat/src/sync/sync_all.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';

final _url = Platform.environment['MAIA_E2E_URL'];
final _key = Platform.environment['MAIA_E2E_KEY'] ?? 'fitfat-sync-key';

/// Tables the phone never pushes on purpose: the server owns the finance pool,
/// receipts are an upload queue, catalogues are server indexes, and the outbox
/// is local bookkeeping.
const _notPushedByDesign = {
  'accounts',
  'transactions',
  'fx_rates',
  'receipts',
  'exercise_catalog',
  'ingredient_catalog',
  'sync_deletes',
};

/// Columns that hold a phone-local file path. They cannot match across phones;
/// what matters for them is whether the file itself reached the server.
const _localPathColumns = {
  'ingredient_pictures': {'image_path'},
  'note_audio': {'audio_path'},
  'exercises': {'image_path', 'video_path'},
};

const day = 1795824000000; // a start-of-day, close to "now"
const hour = 3600000;

Future<void> seed(AppDatabase db, String audioPath) async {
  Future<void> ins(String table, Map<String, Object?> row) => db.customStatement(
    'INSERT INTO $table (${row.keys.join(', ')}) '
    'VALUES (${List.filled(row.length, '?').join(', ')})',
    row.values.toList(),
  );

  await ins('tags', {
    'id': 'e2e-tag1',
    'name': 'E2E Health',
    'color': 4283215696,
    'sort_order': 3,
    'created_at': day,
    'updated_at': day + 1,
  });
  await ins('exercises', {
    'id': 'e2e-ex1',
    'name': 'E2E Press',
    'exercise_type': 'weightlifting',
    'body_part': 'chest',
    'equipment': 'barbell',
    'primary_muscle': 'pectorals',
    'secondary_muscle': 'triceps',
    'instructions': '["lie down","press"]',
    'tips': '["breathe"]',
    'faqs': '[{"q":"why","a":"because"}]',
    'keywords': '["push"]',
    'similar_to': 'bench-press',
    'tags': '["E2E Health"]',
    'is_canonical': 0,
    'met': 5.5,
    'created_at': day,
  });
  await ins('stores', {'id': 'e2e-st1', 'name': 'E2E Store', 'created_at': day});
  await ins('ingredients', {
    'id': 'e2e-ing1',
    'name': 'E2E Oats',
    'calories_per100g': 389.0,
    'protein_per100g': 16.9,
    'carbs_per100g': 66.3,
    'fat_per100g': 6.9,
    'sodium_per100g': 0.002,
    'fiber_per100g': 10.6,
    'sugar_per100g': 0.9,
    'is_archived': 0,
    'brand': 'E2E Brand',
    'barcode': '4006381333931',
    'created_at': day,
  });
  await ins('ingredient_pictures', {
    'id': 'e2e-pic1',
    'ingredient_id': 'e2e-ing1',
    'image_path': '/data/user/0/app/pictures/e2e-pic1.jpg',
    'sort_order': 0,
    'created_at': day,
  });
  await ins('ingredient_prices', {
    'id': 'e2e-pr1',
    'ingredient_id': 'e2e-ing1',
    'store_id': 'e2e-st1',
    'price': 2.49,
    'currency_code': 'EUR',
    'package_grams': 500.0,
    'source_url': 'https://example.com/oats',
    'recorded_at': day,
    'created_at': day,
  });
  // Every ingredient has its derived 1:1 food.
  await ins('foods', {
    'id': 'i:e2e-ing1',
    'name': 'E2E Oats',
    'created_at': day,
  });
  await ins('foods', {
    'id': 'e2e-food1',
    'name': 'E2E Porridge',
    'created_at': day,
    'cooked_weight': 800.0,
    'finished_at': day + 2 * hour,
  });
  await ins('foods', {
    'id': 'e2e-food2',
    'name': 'E2E Old recipe',
    'created_at': day,
    'archived_at': day + hour,
    'cooked_weight': 300.0,
  });
  await ins('food_ingredients', {
    'food_id': 'i:e2e-ing1',
    'ingredient_id': 'e2e-ing1',
    'amount': 100.0,
  });
  await ins('food_ingredients', {
    'food_id': 'e2e-food1',
    'ingredient_id': 'e2e-ing1',
    'amount': 300.0,
  });
  await ins('food_ingredients', {
    'food_id': 'e2e-food2',
    'ingredient_id': 'e2e-ing1',
    'amount': 150.0,
  });
  await ins('meals', {
    'id': 'e2e-meal1',
    'name': 'E2E Lunch',
    'eaten_at': day + 12 * hour,
    'created_at': day + 12 * hour,
  });
  await ins('meals', {
    'id': 'e2e-meal2',
    'name': 'E2E Deleted meal',
    'eaten_at': day + 8 * hour,
    'created_at': day + 8 * hour,
    'deleted_at': day + 9 * hour,
  });
  await ins('meal_foods', {
    'id': 'e2e-mf1',
    'meal_id': 'e2e-meal1',
    'food_id': 'e2e-food1',
    'amount': 250.0,
    'calories': 364.7,
    'protein': 15.8,
    'carbs': 62.2,
    'fat': 6.5,
    'sodium': 0.0019,
    'fiber': 9.9,
    'sugar': 0.8,
  });
  await ins('meal_foods', {
    'id': 'e2e-mf2',
    'meal_id': 'e2e-meal1',
    'food_id': 'i:e2e-ing1',
    'amount': 40.0,
    'calories': 155.6,
    'protein': 6.8,
    'carbs': 26.5,
    'fat': 2.8,
    'sodium': 0.0008,
    'fiber': 4.2,
    'sugar': 0.4,
  });
  await ins('workout_templates', {
    'id': 'e2e-tpl1',
    'name': 'E2E Push day',
    'notes': 'template notes',
    'start_date': day,
    'recurrence': '{"type":"weekly","weekdays":[1,4]}',
    'excluded_dates': '[${day + 7 * 24 * hour}]',
    'source_routine_id': 'e2e-r1',
    'created_at': day,
    'updated_at': day + 1,
  });
  await ins('workout_template_exercises', {
    'id': 'e2e-wte1',
    'template_id': 'e2e-tpl1',
    'exercise_id': 'e2e-ex1',
    'sort_order': 0,
    'notes': 'template exercise notes',
  });
  await ins('workout_template_sets', {
    'id': 'e2e-wts1',
    'template_exercise_id': 'e2e-wte1',
    'set_number': 1,
    'reps': 8,
    'weight_kg': 60.0,
    'rest_seconds': 90,
    'duration_minutes': 2,
    'distance_meters': 10.0,
  });
  await ins('workouts', {
    'id': 'e2e-w1',
    'name': 'E2E Push day',
    'date': day,
    'started_at': day + 7 * hour,
    'completed_at': day + 8 * hour,
    'notes': 'workout notes',
    'routine_id': 'e2e-r1',
    'template_id': 'e2e-tpl1',
    'created_at': day + 7 * hour,
  });
  await ins('workouts', {
    'id': 'e2e-w2',
    'name': 'E2E Deleted workout',
    'date': day,
    'created_at': day,
    'deleted_at': day + hour,
  });
  await ins('workout_exercises', {
    'id': 'e2e-we1',
    'workout_id': 'e2e-w1',
    'exercise_id': 'e2e-ex1',
    'sort_order': 0,
    'notes': 'exercise notes',
  });
  await ins('exercise_sets', {
    'id': 'e2e-set1',
    'workout_exercise_id': 'e2e-we1',
    'set_number': 1,
    'reps': 8,
    'weight_kg': 60.0,
    'rest_seconds': 90,
    'actual_reps': 7,
    'actual_weight_kg': 62.5,
    'actual_rest_seconds': 95,
    'completed_at': day + 7 * hour + 600000,
    'duration_minutes': 2,
    'distance_meters': 10.0,
    'actual_duration_minutes': 3,
    'actual_distance_meters': 12.0,
    'notes': 'set notes',
  });
  await ins('tasks', {
    'id': 'e2e-task1',
    'date': day,
    'title': 'E2E Task',
    'done': 0,
    'task_status': 0,
    'carry_over': 0,
    'sort_order': 2,
    'due_date': day + 24 * hour,
    'due_time_minutes': 600,
    'start_time_minutes': 540,
    'end_time_minutes': 600,
    'notes': 'task notes',
    'workout_id': 'e2e-w1',
    'workout_template_id': 'e2e-tpl1',
    'recurrence': '{"type":"daily"}',
    'series_id': 'e2e-series',
    'created_at': day,
  });
  await ins('tasks', {
    'id': 'e2e-task2',
    'date': day,
    'title': 'E2E Deleted task',
    'done': 1,
    'task_status': 1,
    'carry_over': 1,
    'sort_order': 0,
    'created_at': day,
    'deleted_at': day + hour,
  });
  await ins('notes', {
    'id': 'e2e-note1',
    'title': 'E2E Note',
    'body': 'line one\nline two',
    'updated_at': day + 1,
    'created_at': day,
  });
  await ins('notes', {
    'id': 'e2e-note2',
    'title': 'E2E Deleted note',
    'body': '',
    'updated_at': day + 1,
    'created_at': day,
    'deleted_at': day + hour,
  });
  await ins('goals', {
    'id': 'e2e-goal1',
    'title': 'E2E Goal',
    'description': 'goal description',
    'start_date': day,
    'end_date': day + 90 * 24 * hour,
    'status': 'active',
    'target_type': 'numeric',
    'target_value': 75.0,
    'baseline_value': 82.0,
    'unit': 'kg',
    'reminder_enabled': 1,
    'reminder_time_minutes': 480,
    'track_source': 'body_weight',
    'track_param': 'e2e-param',
    'created_at': day,
    'updated_at': day + 1,
  });
  await ins('goal_progress_entries', {
    'id': 'e2e-gp1',
    'goal_id': 'e2e-goal1',
    'recorded_at': day,
    'value': 80.5,
    'note': 'progress note',
    'created_at': day,
  });
  await ins('task_goals', {
    'task_id': 'e2e-task1',
    'goal_id': 'e2e-goal1',
    'label': 'supports',
  });
  await ins('task_notes', {
    'task_id': 'e2e-task1',
    'note_id': 'e2e-note1',
    'label': 'reference',
  });
  await ins('goal_notes', {
    'goal_id': 'e2e-goal1',
    'note_id': 'e2e-note1',
    'label': 'journal',
  });
  await ins('goal_workouts', {
    'goal_id': 'e2e-goal1',
    'workout_id': 'e2e-w1',
    'label': 'counts',
  });
  await ins('note_workouts', {
    'note_id': 'e2e-note1',
    'workout_id': 'e2e-w1',
    'label': 'log',
  });
  await ins('task_tags', {'tag_id': 'e2e-tag1', 'task_id': 'e2e-task1'});
  await ins('goal_tags', {'tag_id': 'e2e-tag1', 'goal_id': 'e2e-goal1'});
  await ins('note_tags', {'tag_id': 'e2e-tag1', 'note_id': 'e2e-note1'});
  await ins('note_audio', {
    'id': 'e2e-na1',
    'note_id': 'e2e-note1',
    'audio_path': audioPath,
    'duration_ms': 1234,
    'position': 0,
    'created_at': day,
  });
  await ins('body_metrics', {
    'id': 'e2e-bm1',
    'date': day,
    'weight_kg': 80.5,
    'height_cm': 181.0,
    'created_at': day,
  });
  await ins('body_metrics', {
    'id': 'e2e-bm2',
    'date': day - 24 * hour,
    'weight_kg': 81.0,
    'created_at': day,
    'deleted_at': day + hour,
  });
}

typedef Snapshot = Map<String, Map<String, Map<String, Object?>>>;

/// Every table, keyed by primary key, as plain column maps.
Future<Snapshot> snapshot(AppDatabase db) async {
  final out = <String, Map<String, Map<String, Object?>>>{};
  for (final table in db.allTables) {
    final name = table.actualTableName;
    final pk = [for (final c in table.$primaryKey) c.name]..sort();
    final rows = await db.customSelect('SELECT * FROM $name').get();
    out[name] = {
      for (final row in rows)
        pk.map((c) => '${row.data[c]}').join('|'): Map.of(row.data),
    };
  }
  return out;
}

/// Human-readable differences between [before] (the phone that pushed) and
/// [after] (a fresh phone that pulled), limited to tables the phone pushes.
List<String> diff(Snapshot before, Snapshot after) {
  final problems = <String>[];
  for (final table in before.keys.toList()..sort()) {
    if (_notPushedByDesign.contains(table)) continue;
    final a = before[table]!;
    final b = after[table] ?? const {};
    final skip = _localPathColumns[table] ?? const <String>{};
    for (final key in a.keys) {
      final rowA = a[key]!;
      final rowB = b[key];
      if (rowB == null) {
        if (rowA['deleted_at'] != null) continue; // a tombstone may be purged
        problems.add('$table[$key]: row missing after restore');
        continue;
      }
      for (final col in rowA.keys) {
        if (skip.contains(col)) continue;
        final va = rowA[col];
        final vb = rowB[col];
        final same = va is num && vb is num
            ? (va - vb).abs() < 1e-9
            : va == vb;
        if (!same) problems.add('$table[$key].$col: $va -> $vb');
      }
    }
    for (final key in b.keys) {
      if (!a.containsKey(key)) problems.add('$table[$key]: extra row after restore');
    }
  }
  return problems;
}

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
          if (!_notPushedByDesign.contains(t) && seeded[t]!.isEmpty) t,
      ];

      // ignore: avoid_print
      print([
        '== pull failures (${pullFailures.length})',
        ...pullFailures,
        '== phone A changed by its own sync (${selfChanges.length})',
        ...selfChanges,
        '== lost or altered on a restored phone (${lost.length})',
        ...lost,
        '== tables with no seed rows: $untested',
      ].join('\n'));

      expect(pullFailures, isEmpty);
      expect(untested, isEmpty);
      expect(lost, isEmpty);
    },
    skip: _url == null,
    timeout: const Timeout(Duration(minutes: 3)),
  );
}
