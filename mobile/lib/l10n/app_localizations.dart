// ignore_for_file: deprecated_member_use
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:intl/intl.dart' as intl;

import 'app_localizations_en.dart';
import 'app_localizations_es.dart';
import 'app_localizations_fr.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of AppLocalizations
/// returned by `AppLocalizations.of(context)`.
///
/// Applications need to include `AppLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/app_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: AppLocalizations.localizationsDelegates,
///   supportedLocales: AppLocalizations.supportedLocales,
///   home: MyApplicationHome(),
/// );
/// ```
///
/// ## Update pubspec.yaml
///
/// Please make sure to update your pubspec.yaml to include the following
/// packages:
///
/// ```yaml
/// dependencies:
///   # Internationalization support.
///   flutter_localizations:
///     sdk: flutter
///   intl: any # Use the pinned version from flutter_localizations
///
///   # Rest of dependencies
/// ```
///
/// ## iOS Applications
///
/// iOS applications define key application metadata, including supported
/// locales, in an Info.plist file that is built into the application bundle.
/// To configure the locales supported by your app, you’ll need to edit this
/// file.
///
/// First, open your project’s ios/Runner.xcworkspace Xcode workspace file.
/// Then, in the Project Navigator, open the Info.plist file under the Runner
/// project’s Runner folder.
///
/// Next, select the Information Property List item, select Add Item from the
/// Editor menu, then select Localizations from the pop-up menu.
///
/// Select and expand the newly-created Localizations item then, for each
/// locale your application supports, add a new item and select the locale
/// you wish to add from the pop-up menu in the Value field. This list should
/// be consistent with the languages listed in the AppLocalizations.supportedLocales
/// property.
abstract class AppLocalizations {
  AppLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static AppLocalizations? of(BuildContext context) {
    return Localizations.of<AppLocalizations>(context, AppLocalizations);
  }

  static const LocalizationsDelegate<AppLocalizations> delegate =
      _AppLocalizationsDelegate();

  /// A list of this localizations delegate along with the default localizations
  /// delegates.
  ///
  /// Returns a list of localizations delegates containing this delegate along with
  /// GlobalMaterialLocalizations.delegate, GlobalCupertinoLocalizations.delegate,
  /// and GlobalWidgetsLocalizations.delegate.
  ///
  /// Additional delegates can be added by appending to this list in
  /// MaterialApp. This list does not have to be used at all if a custom list
  /// of delegates is preferred or required.
  static const List<LocalizationsDelegate<dynamic>> localizationsDelegates =
      <LocalizationsDelegate<dynamic>>[
        delegate,
        GlobalMaterialLocalizations.delegate,
        GlobalCupertinoLocalizations.delegate,
        GlobalWidgetsLocalizations.delegate,
      ];

  /// A list of this localizations delegate's supported locales.
  static const List<Locale> supportedLocales = <Locale>[
    Locale('en'),
    Locale('fr'),
    Locale('es'),
  ];

  /// No description provided for @appTitle.
  ///
  /// In en, this message translates to:
  /// **'Maia'**
  String get appTitle;

  /// No description provided for @tabDashboard.
  ///
  /// In en, this message translates to:
  /// **'Dashboard'**
  String get tabDashboard;

  /// No description provided for @tabExercise.
  ///
  /// In en, this message translates to:
  /// **'Exercise'**
  String get tabExercise;

  /// No description provided for @tabDiet.
  ///
  /// In en, this message translates to:
  /// **'Diet'**
  String get tabDiet;

  /// No description provided for @tabSettings.
  ///
  /// In en, this message translates to:
  /// **'Settings'**
  String get tabSettings;

  /// No description provided for @tabPlan.
  ///
  /// In en, this message translates to:
  /// **'Plan'**
  String get tabPlan;

  /// No description provided for @tabNotes.
  ///
  /// In en, this message translates to:
  /// **'Notes'**
  String get tabNotes;

  /// No description provided for @dashboardAppBar.
  ///
  /// In en, this message translates to:
  /// **'Dashboard'**
  String get dashboardAppBar;

  /// No description provided for @dashboardTodayCalories.
  ///
  /// In en, this message translates to:
  /// **'Today\'s Calories'**
  String get dashboardTodayCalories;

  /// No description provided for @dashboardLatestWorkout.
  ///
  /// In en, this message translates to:
  /// **'Latest Workout'**
  String get dashboardLatestWorkout;

  /// No description provided for @dashboardNoWorkouts.
  ///
  /// In en, this message translates to:
  /// **'No completed workouts yet.'**
  String get dashboardNoWorkouts;

  /// No description provided for @dashboardWelcomeTitle.
  ///
  /// In en, this message translates to:
  /// **'Welcome to Maia'**
  String get dashboardWelcomeTitle;

  /// No description provided for @dashboardWelcomeBody.
  ///
  /// In en, this message translates to:
  /// **'Start by adding an ingredient, a meal, or a workout.'**
  String get dashboardWelcomeBody;

  /// No description provided for @dashboardWelcomeActionIngredients.
  ///
  /// In en, this message translates to:
  /// **'Add an ingredient'**
  String get dashboardWelcomeActionIngredients;

  /// No description provided for @dashboardWelcomeActionMeals.
  ///
  /// In en, this message translates to:
  /// **'Log a meal'**
  String get dashboardWelcomeActionMeals;

  /// No description provided for @dashboardWelcomeActionWorkouts.
  ///
  /// In en, this message translates to:
  /// **'Add a workout'**
  String get dashboardWelcomeActionWorkouts;

  /// No description provided for @dashboardDurationMin.
  ///
  /// In en, this message translates to:
  /// **'Duration: {minutes} min'**
  String dashboardDurationMin(int minutes);

  /// No description provided for @dashboardCaloriesValue.
  ///
  /// In en, this message translates to:
  /// **'{calories} kcal'**
  String dashboardCaloriesValue(String calories);

  /// No description provided for @dashboardError.
  ///
  /// In en, this message translates to:
  /// **'Error: {message}'**
  String dashboardError(String message);

  /// No description provided for @dashboardGreetingMorning.
  ///
  /// In en, this message translates to:
  /// **'Good morning'**
  String get dashboardGreetingMorning;

  /// No description provided for @dashboardGreetingAfternoon.
  ///
  /// In en, this message translates to:
  /// **'Good afternoon'**
  String get dashboardGreetingAfternoon;

  /// No description provided for @dashboardGreetingEvening.
  ///
  /// In en, this message translates to:
  /// **'Good evening'**
  String get dashboardGreetingEvening;

  /// No description provided for @dashboardMacroCalories.
  ///
  /// In en, this message translates to:
  /// **'Calories'**
  String get dashboardMacroCalories;

  /// No description provided for @dashboardMacroFiber.
  ///
  /// In en, this message translates to:
  /// **'Fiber'**
  String get dashboardMacroFiber;

  /// No description provided for @dashboardMacroProtein.
  ///
  /// In en, this message translates to:
  /// **'Protein'**
  String get dashboardMacroProtein;

  /// No description provided for @dashboardMacroCarbs.
  ///
  /// In en, this message translates to:
  /// **'Carbs'**
  String get dashboardMacroCarbs;

  /// No description provided for @dashboardMacroFat.
  ///
  /// In en, this message translates to:
  /// **'Fat'**
  String get dashboardMacroFat;

  /// No description provided for @dashboardContinueWorkout.
  ///
  /// In en, this message translates to:
  /// **'Continue workout'**
  String get dashboardContinueWorkout;

  /// No description provided for @dashboardOpenWorkout.
  ///
  /// In en, this message translates to:
  /// **'Open workout'**
  String get dashboardOpenWorkout;

  /// No description provided for @dashboardCalorieTarget.
  ///
  /// In en, this message translates to:
  /// **'Daily calorie target'**
  String get dashboardCalorieTarget;

  /// No description provided for @dashboardConsumedOfTarget.
  ///
  /// In en, this message translates to:
  /// **'{consumed} / {target} kcal'**
  String dashboardConsumedOfTarget(String consumed, String target);

  /// No description provided for @dashboardMacroProgress.
  ///
  /// In en, this message translates to:
  /// **'{consumed} / {target} g'**
  String dashboardMacroProgress(String consumed, String target);

  /// No description provided for @dashboardWeightTrend.
  ///
  /// In en, this message translates to:
  /// **'Weight trend'**
  String get dashboardWeightTrend;

  /// No description provided for @dashboardWeeklyWorkout.
  ///
  /// In en, this message translates to:
  /// **'Weekly workout'**
  String get dashboardWeeklyWorkout;

  /// No description provided for @dashboardVolume.
  ///
  /// In en, this message translates to:
  /// **'Volume'**
  String get dashboardVolume;

  /// No description provided for @dashboardDaysTrained.
  ///
  /// In en, this message translates to:
  /// **'Days'**
  String get dashboardDaysTrained;

  /// No description provided for @dashboardDaysTrainedValue.
  ///
  /// In en, this message translates to:
  /// **'{count}/7'**
  String dashboardDaysTrainedValue(int count);

  /// No description provided for @dashboardHoursTrained.
  ///
  /// In en, this message translates to:
  /// **'Time'**
  String get dashboardHoursTrained;

  /// No description provided for @dashboardHoursTrainedHours.
  ///
  /// In en, this message translates to:
  /// **'{hours} h'**
  String dashboardHoursTrainedHours(Object hours);

  /// No description provided for @dashboardHoursTrainedMinutes.
  ///
  /// In en, this message translates to:
  /// **'{minutes} m'**
  String dashboardHoursTrainedMinutes(String minutes);

  /// No description provided for @dashboardHoursTrainedHoursMinutes.
  ///
  /// In en, this message translates to:
  /// **'{hours} h {minutes} m'**
  String dashboardHoursTrainedHoursMinutes(Object hours, Object minutes);

  /// No description provided for @dashboardGoalsTitle.
  ///
  /// In en, this message translates to:
  /// **'Goals'**
  String get dashboardGoalsTitle;

  /// No description provided for @dashboardGoalsEmpty.
  ///
  /// In en, this message translates to:
  /// **'No active goals'**
  String get dashboardGoalsEmpty;

  /// No description provided for @dashboardGoalsCta.
  ///
  /// In en, this message translates to:
  /// **'Goals'**
  String get dashboardGoalsCta;

  /// No description provided for @dashboardAddTitle.
  ///
  /// In en, this message translates to:
  /// **'Add'**
  String get dashboardAddTitle;

  /// No description provided for @dietAddMeal.
  ///
  /// In en, this message translates to:
  /// **'Meal'**
  String get dietAddMeal;

  /// No description provided for @dietAddRecipe.
  ///
  /// In en, this message translates to:
  /// **'Recipe'**
  String get dietAddRecipe;

  /// No description provided for @dietAddIngredient.
  ///
  /// In en, this message translates to:
  /// **'Ingredient'**
  String get dietAddIngredient;

  /// No description provided for @dashboardMinutes.
  ///
  /// In en, this message translates to:
  /// **'Minutes'**
  String get dashboardMinutes;

  /// No description provided for @dashboardUpcomingTasks.
  ///
  /// In en, this message translates to:
  /// **'Upcoming tasks'**
  String get dashboardUpcomingTasks;

  /// No description provided for @dashboardNoUpcomingTasks.
  ///
  /// In en, this message translates to:
  /// **'No upcoming timed tasks.'**
  String get dashboardNoUpcomingTasks;

  /// No description provided for @dashboardSeeAllTasks.
  ///
  /// In en, this message translates to:
  /// **'See all {count} tasks'**
  String dashboardSeeAllTasks(String count);

  /// No description provided for @dashboardCalorieTargetEmptyTitle.
  ///
  /// In en, this message translates to:
  /// **'Complete your profile'**
  String get dashboardCalorieTargetEmptyTitle;

  /// No description provided for @dashboardCalorieTargetEmptyBody.
  ///
  /// In en, this message translates to:
  /// **'Add your age, gender, weight and height to see your daily calorie target.'**
  String get dashboardCalorieTargetEmptyBody;

  /// No description provided for @dashboardMacroEmptyTitle.
  ///
  /// In en, this message translates to:
  /// **'Complete your profile'**
  String get dashboardMacroEmptyTitle;

  /// No description provided for @dashboardMacroEmptyBody.
  ///
  /// In en, this message translates to:
  /// **'Add your profile details to see macro targets.'**
  String get dashboardMacroEmptyBody;

  /// No description provided for @dashboardMacroEmptyCta.
  ///
  /// In en, this message translates to:
  /// **'Complete profile'**
  String get dashboardMacroEmptyCta;

  /// No description provided for @dashboardWeeklyEmptyTitle.
  ///
  /// In en, this message translates to:
  /// **'No workouts yet'**
  String get dashboardWeeklyEmptyTitle;

  /// No description provided for @dashboardWeeklyEmptyBody.
  ///
  /// In en, this message translates to:
  /// **'Log your first workout or sync from server.'**
  String get dashboardWeeklyEmptyBody;

  /// No description provided for @dashboardWeeklyEmptyCtaCreate.
  ///
  /// In en, this message translates to:
  /// **'Add workout'**
  String get dashboardWeeklyEmptyCtaCreate;

  /// No description provided for @dashboardWeeklyEmptyCtaSync.
  ///
  /// In en, this message translates to:
  /// **'Sync exercises'**
  String get dashboardWeeklyEmptyCtaSync;

  /// No description provided for @dashboardUpcomingEmptyCta.
  ///
  /// In en, this message translates to:
  /// **'Add task'**
  String get dashboardUpcomingEmptyCta;

  /// No description provided for @dashboardLatestEmptyCta.
  ///
  /// In en, this message translates to:
  /// **'Add workout'**
  String get dashboardLatestEmptyCta;

  /// No description provided for @exerciseListAppBar.
  ///
  /// In en, this message translates to:
  /// **'Exercises'**
  String get exerciseListAppBar;

  /// No description provided for @exerciseListManageBtn.
  ///
  /// In en, this message translates to:
  /// **'Manage Exercises'**
  String get exerciseListManageBtn;

  /// No description provided for @exerciseListSearchHint.
  ///
  /// In en, this message translates to:
  /// **'Search exercises'**
  String get exerciseListSearchHint;

  /// No description provided for @exerciseFilterType.
  ///
  /// In en, this message translates to:
  /// **'Type'**
  String get exerciseFilterType;

  /// No description provided for @exerciseFilterBodyPart.
  ///
  /// In en, this message translates to:
  /// **'Body part'**
  String get exerciseFilterBodyPart;

  /// No description provided for @exerciseFilterEquipment.
  ///
  /// In en, this message translates to:
  /// **'Equipment'**
  String get exerciseFilterEquipment;

  /// No description provided for @exerciseFilterMuscle.
  ///
  /// In en, this message translates to:
  /// **'Muscle'**
  String get exerciseFilterMuscle;

  /// No description provided for @exerciseFilterResults.
  ///
  /// In en, this message translates to:
  /// **'{count} exercises'**
  String exerciseFilterResults(int count);

  /// No description provided for @exerciseFilterClear.
  ///
  /// In en, this message translates to:
  /// **'Clear'**
  String get exerciseFilterClear;

  /// No description provided for @exerciseFilterApply.
  ///
  /// In en, this message translates to:
  /// **'Apply'**
  String get exerciseFilterApply;

  /// No description provided for @exerciseFilterNoResults.
  ///
  /// In en, this message translates to:
  /// **'No exercises match'**
  String get exerciseFilterNoResults;

  /// No description provided for @exerciseFilterSearchOptions.
  ///
  /// In en, this message translates to:
  /// **'Search options'**
  String get exerciseFilterSearchOptions;

  /// No description provided for @exerciseDetailTabHistory.
  ///
  /// In en, this message translates to:
  /// **'History'**
  String get exerciseDetailTabHistory;

  /// No description provided for @exerciseDetailTabDetails.
  ///
  /// In en, this message translates to:
  /// **'Details'**
  String get exerciseDetailTabDetails;

  /// No description provided for @emptyExercisesTitle.
  ///
  /// In en, this message translates to:
  /// **'No exercises yet'**
  String get emptyExercisesTitle;

  /// No description provided for @emptyExercisesBody.
  ///
  /// In en, this message translates to:
  /// **'Create exercises to plan your workouts.'**
  String get emptyExercisesBody;

  /// No description provided for @emptyExercisesCta.
  ///
  /// In en, this message translates to:
  /// **'Add exercise'**
  String get emptyExercisesCta;

  /// No description provided for @activeWorkoutAddExercise.
  ///
  /// In en, this message translates to:
  /// **'Add Exercise'**
  String get activeWorkoutAddExercise;

  /// No description provided for @activeWorkoutAddExerciseTooltip.
  ///
  /// In en, this message translates to:
  /// **'Search and add exercises to this workout'**
  String get activeWorkoutAddExerciseTooltip;

  /// No description provided for @activeWorkoutPlannedSetsTitle.
  ///
  /// In en, this message translates to:
  /// **'Planned sets for {exercise}'**
  String activeWorkoutPlannedSetsTitle(String exercise);

  /// No description provided for @activeWorkoutPlannedRepsLabel.
  ///
  /// In en, this message translates to:
  /// **'Reps'**
  String get activeWorkoutPlannedRepsLabel;

  /// No description provided for @activeWorkoutPlannedWeightLabel.
  ///
  /// In en, this message translates to:
  /// **'Weight'**
  String get activeWorkoutPlannedWeightLabel;

  /// No description provided for @activeWorkoutReorderSets.
  ///
  /// In en, this message translates to:
  /// **'Reorder sets'**
  String get activeWorkoutReorderSets;

  /// No description provided for @activeWorkoutEditPlannedTitle.
  ///
  /// In en, this message translates to:
  /// **'Edit planned set'**
  String get activeWorkoutEditPlannedTitle;

  /// No description provided for @commonRemove.
  ///
  /// In en, this message translates to:
  /// **'Remove'**
  String get commonRemove;

  /// No description provided for @activeWorkoutPrevExercise.
  ///
  /// In en, this message translates to:
  /// **'Previous exercise'**
  String get activeWorkoutPrevExercise;

  /// No description provided for @activeWorkoutNextExercise.
  ///
  /// In en, this message translates to:
  /// **'Next exercise'**
  String get activeWorkoutNextExercise;

  /// No description provided for @activeWorkoutInThisWorkout.
  ///
  /// In en, this message translates to:
  /// **'In This Workout'**
  String get activeWorkoutInThisWorkout;

  /// No description provided for @activeWorkoutAllExercises.
  ///
  /// In en, this message translates to:
  /// **'All Exercises'**
  String get activeWorkoutAllExercises;

  /// No description provided for @activeWorkoutSearchPrompt.
  ///
  /// In en, this message translates to:
  /// **'Type to search exercises'**
  String get activeWorkoutSearchPrompt;

  /// No description provided for @activeWorkoutExerciseNotes.
  ///
  /// In en, this message translates to:
  /// **'Notes'**
  String get activeWorkoutExerciseNotes;

  /// No description provided for @activeWorkoutExerciseInfo.
  ///
  /// In en, this message translates to:
  /// **'Exercise info'**
  String get activeWorkoutExerciseInfo;

  /// No description provided for @activeWorkoutExerciseNotesDialogTitle.
  ///
  /// In en, this message translates to:
  /// **'Exercise notes'**
  String get activeWorkoutExerciseNotesDialogTitle;

  /// No description provided for @activeWorkoutExerciseNotesHint.
  ///
  /// In en, this message translates to:
  /// **'Note what to repeat or change next time (sets, weight, difficulty)…'**
  String get activeWorkoutExerciseNotesHint;

  /// No description provided for @exerciseUsedTitle.
  ///
  /// In en, this message translates to:
  /// **'Exercise in use'**
  String get exerciseUsedTitle;

  /// No description provided for @exerciseUsedBody.
  ///
  /// In en, this message translates to:
  /// **'Used in {count} workout. Delete the workout first to remove this exercise.'**
  String exerciseUsedBody(int count);

  /// No description provided for @exerciseUsedBody_plural.
  ///
  /// In en, this message translates to:
  /// **'Used in {count} workouts. Delete the workouts first to remove this exercise.'**
  String exerciseUsedBody_plural(Object count);

  /// No description provided for @exerciseDetailAppBar.
  ///
  /// In en, this message translates to:
  /// **'Exercise'**
  String get exerciseDetailAppBar;

  /// No description provided for @exerciseDetailNotFound.
  ///
  /// In en, this message translates to:
  /// **'Exercise not found.'**
  String get exerciseDetailNotFound;

  /// No description provided for @exerciseDetailType.
  ///
  /// In en, this message translates to:
  /// **'Type'**
  String get exerciseDetailType;

  /// No description provided for @exerciseDetailBodyPart.
  ///
  /// In en, this message translates to:
  /// **'Body part'**
  String get exerciseDetailBodyPart;

  /// No description provided for @exerciseDetailEquipment.
  ///
  /// In en, this message translates to:
  /// **'Equipment'**
  String get exerciseDetailEquipment;

  /// No description provided for @exerciseDetailPrimaryMuscle.
  ///
  /// In en, this message translates to:
  /// **'Primary muscles'**
  String get exerciseDetailPrimaryMuscle;

  /// No description provided for @exerciseDetailSecondaryMuscle.
  ///
  /// In en, this message translates to:
  /// **'Secondary muscles'**
  String get exerciseDetailSecondaryMuscle;

  /// No description provided for @exerciseDetailInstructions.
  ///
  /// In en, this message translates to:
  /// **'Instructions'**
  String get exerciseDetailInstructions;

  /// No description provided for @exerciseDetailTips.
  ///
  /// In en, this message translates to:
  /// **'Tips'**
  String get exerciseDetailTips;

  /// No description provided for @exerciseDetailFaqs.
  ///
  /// In en, this message translates to:
  /// **'FAQs'**
  String get exerciseDetailFaqs;

  /// No description provided for @exerciseDetailKeywords.
  ///
  /// In en, this message translates to:
  /// **'Keywords'**
  String get exerciseDetailKeywords;

  /// No description provided for @exerciseDetailHistory.
  ///
  /// In en, this message translates to:
  /// **'History'**
  String get exerciseDetailHistory;

  /// No description provided for @exerciseDetailHistoryEmpty.
  ///
  /// In en, this message translates to:
  /// **'No history yet. Add this exercise to a workout to see your stats.'**
  String get exerciseDetailHistoryEmpty;

  /// No description provided for @exerciseDetailBestWeight.
  ///
  /// In en, this message translates to:
  /// **'Best weight'**
  String get exerciseDetailBestWeight;

  /// No description provided for @exerciseDetailBestVolume.
  ///
  /// In en, this message translates to:
  /// **'Best volume'**
  String get exerciseDetailBestVolume;

  /// No description provided for @exerciseDetailBestDuration.
  ///
  /// In en, this message translates to:
  /// **'Best duration'**
  String get exerciseDetailBestDuration;

  /// No description provided for @exerciseDetailTotalWorkouts.
  ///
  /// In en, this message translates to:
  /// **'Workouts'**
  String get exerciseDetailTotalWorkouts;

  /// No description provided for @exerciseDetailTotalSets.
  ///
  /// In en, this message translates to:
  /// **'Sets'**
  String get exerciseDetailTotalSets;

  /// No description provided for @exerciseDetailVolumeOverTime.
  ///
  /// In en, this message translates to:
  /// **'Volume over time'**
  String get exerciseDetailVolumeOverTime;

  /// No description provided for @exerciseDetailDurationOverTime.
  ///
  /// In en, this message translates to:
  /// **'Duration over time'**
  String get exerciseDetailDurationOverTime;

  /// No description provided for @exerciseDetailPlannedVsActual.
  ///
  /// In en, this message translates to:
  /// **'Planned vs actual'**
  String get exerciseDetailPlannedVsActual;

  /// No description provided for @exerciseDetailVolumeAdherence.
  ///
  /// In en, this message translates to:
  /// **'Volume adherence'**
  String get exerciseDetailVolumeAdherence;

  /// No description provided for @exerciseDetailSetsCompleted.
  ///
  /// In en, this message translates to:
  /// **'Sets completed'**
  String get exerciseDetailSetsCompleted;

  /// No description provided for @exerciseDetailAdherenceValue.
  ///
  /// In en, this message translates to:
  /// **'{percent}%'**
  String exerciseDetailAdherenceValue(String percent);

  /// No description provided for @exerciseDetailSetNumber.
  ///
  /// In en, this message translates to:
  /// **'Set {number}'**
  String exerciseDetailSetNumber(int number);

  /// No description provided for @exerciseDetailSetCompleted.
  ///
  /// In en, this message translates to:
  /// **'Completed'**
  String get exerciseDetailSetCompleted;

  /// No description provided for @exerciseDetailSetNotCompleted.
  ///
  /// In en, this message translates to:
  /// **'Not completed'**
  String get exerciseDetailSetNotCompleted;

  /// No description provided for @exerciseDetailSetEmpty.
  ///
  /// In en, this message translates to:
  /// **'—'**
  String get exerciseDetailSetEmpty;

  /// No description provided for @exerciseDetailRepsDelta.
  ///
  /// In en, this message translates to:
  /// **'{delta} reps'**
  String exerciseDetailRepsDelta(String delta);

  /// No description provided for @exerciseDetailWeightDelta.
  ///
  /// In en, this message translates to:
  /// **'{delta} {unit}'**
  String exerciseDetailWeightDelta(String delta, String unit);

  /// No description provided for @exerciseDetailSetRest.
  ///
  /// In en, this message translates to:
  /// **'rest {rest}'**
  String exerciseDetailSetRest(String rest);

  /// No description provided for @exerciseDetailSetRestTook.
  ///
  /// In en, this message translates to:
  /// **'(took {rest})'**
  String exerciseDetailSetRestTook(String rest);

  /// No description provided for @exerciseDetailTrendSame.
  ///
  /// In en, this message translates to:
  /// **'same as previous workout'**
  String get exerciseDetailTrendSame;

  /// No description provided for @exerciseDetailTrendDelta.
  ///
  /// In en, this message translates to:
  /// **'{delta} {unit} vs previous workout'**
  String exerciseDetailTrendDelta(String delta, String unit);

  /// No description provided for @exerciseDetailPrBadge.
  ///
  /// In en, this message translates to:
  /// **'New PR'**
  String get exerciseDetailPrBadge;

  /// No description provided for @exerciseDetailSetHeader.
  ///
  /// In en, this message translates to:
  /// **'Set'**
  String get exerciseDetailSetHeader;

  /// No description provided for @exerciseDetailSetHeaderPlanned.
  ///
  /// In en, this message translates to:
  /// **'Planned'**
  String get exerciseDetailSetHeaderPlanned;

  /// No description provided for @exerciseDetailSetHeaderActual.
  ///
  /// In en, this message translates to:
  /// **'Actual'**
  String get exerciseDetailSetHeaderActual;

  /// No description provided for @exerciseDetailSetHeaderDelta.
  ///
  /// In en, this message translates to:
  /// **'Δ'**
  String get exerciseDetailSetHeaderDelta;

  /// No description provided for @exerciseDetailSetHeaderRest.
  ///
  /// In en, this message translates to:
  /// **'Rest'**
  String get exerciseDetailSetHeaderRest;

  /// No description provided for @exerciseDetailWeightTrend.
  ///
  /// In en, this message translates to:
  /// **'Best weight over time'**
  String get exerciseDetailWeightTrend;

  /// No description provided for @exerciseDetailRepsTrend.
  ///
  /// In en, this message translates to:
  /// **'Reps over time'**
  String get exerciseDetailRepsTrend;

  /// No description provided for @exerciseFormNewTitle.
  ///
  /// In en, this message translates to:
  /// **'New Exercise'**
  String get exerciseFormNewTitle;

  /// No description provided for @exerciseFormEditTitle.
  ///
  /// In en, this message translates to:
  /// **'Edit Exercise'**
  String get exerciseFormEditTitle;

  /// No description provided for @exerciseFormNameLabel.
  ///
  /// In en, this message translates to:
  /// **'Exercise Name'**
  String get exerciseFormNameLabel;

  /// No description provided for @exerciseFormNameHint.
  ///
  /// In en, this message translates to:
  /// **'e.g. Bench Press'**
  String get exerciseFormNameHint;

  /// No description provided for @exerciseFormNameRequired.
  ///
  /// In en, this message translates to:
  /// **'Name is required'**
  String get exerciseFormNameRequired;

  /// No description provided for @exerciseFormTypeLabel.
  ///
  /// In en, this message translates to:
  /// **'Type'**
  String get exerciseFormTypeLabel;

  /// No description provided for @exerciseFormMetLabel.
  ///
  /// In en, this message translates to:
  /// **'Energy cost (MET, optional)'**
  String get exerciseFormMetLabel;

  /// No description provided for @exerciseFormMetHelper.
  ///
  /// In en, this message translates to:
  /// **'Used to estimate calories. Walking is about 3.5, running about 8. Tap a preset or leave empty.'**
  String get exerciseFormMetHelper;

  /// No description provided for @exerciseFormMetInvalid.
  ///
  /// In en, this message translates to:
  /// **'Enter a number from 1 to 25'**
  String get exerciseFormMetInvalid;

  /// No description provided for @metPresetSkating.
  ///
  /// In en, this message translates to:
  /// **'Skating'**
  String get metPresetSkating;

  /// No description provided for @metPresetCycling.
  ///
  /// In en, this message translates to:
  /// **'Cycling'**
  String get metPresetCycling;

  /// No description provided for @metPresetSwimming.
  ///
  /// In en, this message translates to:
  /// **'Swimming'**
  String get metPresetSwimming;

  /// No description provided for @metPresetHiking.
  ///
  /// In en, this message translates to:
  /// **'Hiking'**
  String get metPresetHiking;

  /// No description provided for @metPresetFootball.
  ///
  /// In en, this message translates to:
  /// **'Football'**
  String get metPresetFootball;

  /// No description provided for @exerciseFormSave.
  ///
  /// In en, this message translates to:
  /// **'Save'**
  String get exerciseFormSave;

  /// No description provided for @exerciseFormSaving.
  ///
  /// In en, this message translates to:
  /// **'Saving…'**
  String get exerciseFormSaving;

  /// No description provided for @workoutListAppBar.
  ///
  /// In en, this message translates to:
  /// **'Workouts'**
  String get workoutListAppBar;

  /// No description provided for @templatesTitle.
  ///
  /// In en, this message translates to:
  /// **'Templates'**
  String get templatesTitle;

  /// No description provided for @templatesEmptyTitle.
  ///
  /// In en, this message translates to:
  /// **'No templates yet'**
  String get templatesEmptyTitle;

  /// No description provided for @templatesEmptyBody.
  ///
  /// In en, this message translates to:
  /// **'Create a reusable routine, or save a past workout as a template.'**
  String get templatesEmptyBody;

  /// No description provided for @templatesNew.
  ///
  /// In en, this message translates to:
  /// **'New template'**
  String get templatesNew;

  /// No description provided for @templatesEdit.
  ///
  /// In en, this message translates to:
  /// **'Edit template'**
  String get templatesEdit;

  /// No description provided for @templatesStartToday.
  ///
  /// In en, this message translates to:
  /// **'Start today'**
  String get templatesStartToday;

  /// No description provided for @templatesExercisesCount.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =0{No exercises} =1{1 exercise} other{{count} exercises}}'**
  String templatesExercisesCount(num count);

  /// No description provided for @templatesScheduleOff.
  ///
  /// In en, this message translates to:
  /// **'Not scheduled'**
  String get templatesScheduleOff;

  /// No description provided for @templatesScheduleDaily.
  ///
  /// In en, this message translates to:
  /// **'Every day'**
  String get templatesScheduleDaily;

  /// No description provided for @templatesScheduleWeekly.
  ///
  /// In en, this message translates to:
  /// **'Weekly on {days}'**
  String templatesScheduleWeekly(Object days);

  /// No description provided for @templatesScheduleInterval.
  ///
  /// In en, this message translates to:
  /// **'Every {days} days'**
  String templatesScheduleInterval(Object days);

  /// No description provided for @templatesDeleteConfirmTitle.
  ///
  /// In en, this message translates to:
  /// **'Delete template?'**
  String get templatesDeleteConfirmTitle;

  /// No description provided for @templatesDeleteConfirmBody.
  ///
  /// In en, this message translates to:
  /// **'The blueprint will be deleted. Workouts you already started are kept.'**
  String get templatesDeleteConfirmBody;

  /// No description provided for @templatesAddSet.
  ///
  /// In en, this message translates to:
  /// **'Add set'**
  String get templatesAddSet;

  /// No description provided for @workoutListManageBtn.
  ///
  /// In en, this message translates to:
  /// **'Manage Exercises'**
  String get workoutListManageBtn;

  /// No description provided for @emptyWorkoutsTitle.
  ///
  /// In en, this message translates to:
  /// **'No workouts yet'**
  String get emptyWorkoutsTitle;

  /// No description provided for @emptyWorkoutsBody.
  ///
  /// In en, this message translates to:
  /// **'Plan your first workout and start training.'**
  String get emptyWorkoutsBody;

  /// No description provided for @emptyWorkoutsCta.
  ///
  /// In en, this message translates to:
  /// **'Add workout'**
  String get emptyWorkoutsCta;

  /// No description provided for @workoutDeleted.
  ///
  /// In en, this message translates to:
  /// **'Workout \"{name}\" deleted'**
  String workoutDeleted(String name);

  /// No description provided for @workoutFormTitle.
  ///
  /// In en, this message translates to:
  /// **'New Workout'**
  String get workoutFormTitle;

  /// No description provided for @workoutFormEditTitle.
  ///
  /// In en, this message translates to:
  /// **'Edit Workout'**
  String get workoutFormEditTitle;

  /// No description provided for @workoutFormNameLabel.
  ///
  /// In en, this message translates to:
  /// **'Workout Name'**
  String get workoutFormNameLabel;

  /// No description provided for @workoutFormNameHint.
  ///
  /// In en, this message translates to:
  /// **'e.g. Morning Push'**
  String get workoutFormNameHint;

  /// No description provided for @workoutFormNameRequired.
  ///
  /// In en, this message translates to:
  /// **'Name is required'**
  String get workoutFormNameRequired;

  /// No description provided for @workoutFormDate.
  ///
  /// In en, this message translates to:
  /// **'Date'**
  String get workoutFormDate;

  /// No description provided for @workoutFormAddPlannerTask.
  ///
  /// In en, this message translates to:
  /// **'Add to planner'**
  String get workoutFormAddPlannerTask;

  /// No description provided for @workoutFormAddPlannerTaskSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Creates a \"do this workout\" task on the planner for this date.'**
  String get workoutFormAddPlannerTaskSubtitle;

  /// No description provided for @workoutFormExercises.
  ///
  /// In en, this message translates to:
  /// **'Exercises'**
  String get workoutFormExercises;

  /// No description provided for @workoutFormAddExercise.
  ///
  /// In en, this message translates to:
  /// **'Add exercise'**
  String get workoutFormAddExercise;

  /// No description provided for @workoutFormRemoveSet.
  ///
  /// In en, this message translates to:
  /// **'Remove set'**
  String get workoutFormRemoveSet;

  /// No description provided for @workoutFormReorderExercises.
  ///
  /// In en, this message translates to:
  /// **'Reorder exercises'**
  String get workoutFormReorderExercises;

  /// No description provided for @workoutFormNoExercises.
  ///
  /// In en, this message translates to:
  /// **'No exercises available. Add some first.'**
  String get workoutFormNoExercises;

  /// No description provided for @workoutFormSave.
  ///
  /// In en, this message translates to:
  /// **'Save'**
  String get workoutFormSave;

  /// No description provided for @workoutFormSaving.
  ///
  /// In en, this message translates to:
  /// **'Saving…'**
  String get workoutFormSaving;

  /// No description provided for @workoutFormAddSet.
  ///
  /// In en, this message translates to:
  /// **'Add set'**
  String get workoutFormAddSet;

  /// No description provided for @workoutFormRepsLabel.
  ///
  /// In en, this message translates to:
  /// **'Reps'**
  String get workoutFormRepsLabel;

  /// No description provided for @workoutFormWeightLabel.
  ///
  /// In en, this message translates to:
  /// **'kg'**
  String get workoutFormWeightLabel;

  /// No description provided for @workoutFormDurationLabel.
  ///
  /// In en, this message translates to:
  /// **'min'**
  String get workoutFormDurationLabel;

  /// No description provided for @workoutFormDistanceLabel.
  ///
  /// In en, this message translates to:
  /// **'Distance (m)'**
  String get workoutFormDistanceLabel;

  /// No description provided for @workoutFormSelectExercise.
  ///
  /// In en, this message translates to:
  /// **'Select at least one exercise'**
  String get workoutFormSelectExercise;

  /// No description provided for @workoutFormSearchHint.
  ///
  /// In en, this message translates to:
  /// **'Search exercises'**
  String get workoutFormSearchHint;

  /// No description provided for @workoutFormRestLabel.
  ///
  /// In en, this message translates to:
  /// **'Rest (min)'**
  String get workoutFormRestLabel;

  /// No description provided for @workoutFormSetDoneAt.
  ///
  /// In en, this message translates to:
  /// **'Done at'**
  String get workoutFormSetDoneAt;

  /// No description provided for @workoutFormSetDoneAtTooltip.
  ///
  /// In en, this message translates to:
  /// **'When this set was finished — rest is measured from here'**
  String get workoutFormSetDoneAtTooltip;

  /// No description provided for @workoutFormSetTimeEmpty.
  ///
  /// In en, this message translates to:
  /// **'Set time'**
  String get workoutFormSetTimeEmpty;

  /// No description provided for @workoutFormSetIncomplete.
  ///
  /// In en, this message translates to:
  /// **'Complete every added set with its values (or remove the empty set)'**
  String get workoutFormSetIncomplete;

  /// No description provided for @cardioAddDistance.
  ///
  /// In en, this message translates to:
  /// **'Add distance'**
  String get cardioAddDistance;

  /// No description provided for @workoutFormRemoveExercise.
  ///
  /// In en, this message translates to:
  /// **'Remove exercise'**
  String get workoutFormRemoveExercise;

  /// No description provided for @workoutFormCreateExercise.
  ///
  /// In en, this message translates to:
  /// **'Create new exercise “{query}”'**
  String workoutFormCreateExercise(Object query);

  /// No description provided for @workoutDetailAppBar.
  ///
  /// In en, this message translates to:
  /// **'Workout'**
  String get workoutDetailAppBar;

  /// No description provided for @workoutDetailNotFound.
  ///
  /// In en, this message translates to:
  /// **'Workout not found'**
  String get workoutDetailNotFound;

  /// No description provided for @workoutDetailBtnStart.
  ///
  /// In en, this message translates to:
  /// **'Start'**
  String get workoutDetailBtnStart;

  /// No description provided for @workoutDetailBtnComplete.
  ///
  /// In en, this message translates to:
  /// **'Complete'**
  String get workoutDetailBtnComplete;

  /// No description provided for @workoutDetailStartedAt.
  ///
  /// In en, this message translates to:
  /// **'Started: {time}'**
  String workoutDetailStartedAt(String time);

  /// No description provided for @workoutDetailExercises.
  ///
  /// In en, this message translates to:
  /// **'Exercises'**
  String get workoutDetailExercises;

  /// No description provided for @emptyWorkoutDetailTitle.
  ///
  /// In en, this message translates to:
  /// **'No exercises in this workout'**
  String get emptyWorkoutDetailTitle;

  /// No description provided for @emptyWorkoutDetailBody.
  ///
  /// In en, this message translates to:
  /// **'Add exercises when creating a workout.'**
  String get emptyWorkoutDetailBody;

  /// No description provided for @workoutDetailSetHeaderActual.
  ///
  /// In en, this message translates to:
  /// **'Actual'**
  String get workoutDetailSetHeaderActual;

  /// No description provided for @workoutDetailSetChipRest.
  ///
  /// In en, this message translates to:
  /// **'{planned} · {rest}'**
  String workoutDetailSetChipRest(String planned, String rest);

  /// No description provided for @workoutDetailSetActualsTitle.
  ///
  /// In en, this message translates to:
  /// **'Set {number} — Actuals'**
  String workoutDetailSetActualsTitle(int number);

  /// No description provided for @workoutDetailActualRepsLabel.
  ///
  /// In en, this message translates to:
  /// **'Actual Reps'**
  String get workoutDetailActualRepsLabel;

  /// No description provided for @workoutDetailActualWeightLabel.
  ///
  /// In en, this message translates to:
  /// **'Actual Weight (kg)'**
  String get workoutDetailActualWeightLabel;

  /// No description provided for @workoutDetailActualWeightLabelUnit.
  ///
  /// In en, this message translates to:
  /// **'Actual Weight ({unit})'**
  String workoutDetailActualWeightLabelUnit(String unit);

  /// No description provided for @workoutDetailActualDurationLabel.
  ///
  /// In en, this message translates to:
  /// **'Duration (min)'**
  String get workoutDetailActualDurationLabel;

  /// No description provided for @workoutDetailActualDistanceLabel.
  ///
  /// In en, this message translates to:
  /// **'Distance (m)'**
  String get workoutDetailActualDistanceLabel;

  /// No description provided for @workoutDetailSetCount.
  ///
  /// In en, this message translates to:
  /// **'{count} set'**
  String workoutDetailSetCount(int count);

  /// No description provided for @workoutDetailSetCount_plural.
  ///
  /// In en, this message translates to:
  /// **'{count} sets'**
  String workoutDetailSetCount_plural(Object count);

  /// No description provided for @ingredientListAppBar.
  ///
  /// In en, this message translates to:
  /// **'Ingredients'**
  String get ingredientListAppBar;

  /// No description provided for @emptyIngredientsTitle.
  ///
  /// In en, this message translates to:
  /// **'No ingredients yet'**
  String get emptyIngredientsTitle;

  /// No description provided for @emptyIngredientsBody.
  ///
  /// In en, this message translates to:
  /// **'Add your first ingredient to start building meals.'**
  String get emptyIngredientsBody;

  /// No description provided for @emptyIngredientsCta.
  ///
  /// In en, this message translates to:
  /// **'Add ingredient'**
  String get emptyIngredientsCta;

  /// No description provided for @ingredientArchived.
  ///
  /// In en, this message translates to:
  /// **'Ingredient \"{name}\" archived'**
  String ingredientArchived(String name);

  /// No description provided for @ingredientFormNewTitle.
  ///
  /// In en, this message translates to:
  /// **'New Ingredient'**
  String get ingredientFormNewTitle;

  /// No description provided for @ingredientFormEditTitle.
  ///
  /// In en, this message translates to:
  /// **'Edit Ingredient'**
  String get ingredientFormEditTitle;

  /// No description provided for @ingredientFormNameLabel.
  ///
  /// In en, this message translates to:
  /// **'Name'**
  String get ingredientFormNameLabel;

  /// No description provided for @ingredientFormNameHint.
  ///
  /// In en, this message translates to:
  /// **'e.g. Chicken Breast'**
  String get ingredientFormNameHint;

  /// No description provided for @ingredientFormNameRequired.
  ///
  /// In en, this message translates to:
  /// **'Name is required'**
  String get ingredientFormNameRequired;

  /// No description provided for @ingredientFormCaloriesLabel.
  ///
  /// In en, this message translates to:
  /// **'Calories (per 100g)'**
  String get ingredientFormCaloriesLabel;

  /// No description provided for @ingredientFormCaloriesSuffix.
  ///
  /// In en, this message translates to:
  /// **'kcal'**
  String get ingredientFormCaloriesSuffix;

  /// No description provided for @ingredientFormProteinLabel.
  ///
  /// In en, this message translates to:
  /// **'Protein (per 100g)'**
  String get ingredientFormProteinLabel;

  /// No description provided for @ingredientFormProteinSuffix.
  ///
  /// In en, this message translates to:
  /// **'g'**
  String get ingredientFormProteinSuffix;

  /// No description provided for @ingredientFormCarbsLabel.
  ///
  /// In en, this message translates to:
  /// **'Carbs (per 100g)'**
  String get ingredientFormCarbsLabel;

  /// No description provided for @ingredientFormCarbsSuffix.
  ///
  /// In en, this message translates to:
  /// **'g'**
  String get ingredientFormCarbsSuffix;

  /// No description provided for @ingredientFormFatLabel.
  ///
  /// In en, this message translates to:
  /// **'Fat (per 100g)'**
  String get ingredientFormFatLabel;

  /// No description provided for @ingredientFormFatSuffix.
  ///
  /// In en, this message translates to:
  /// **'g'**
  String get ingredientFormFatSuffix;

  /// No description provided for @ingredientFormSodiumLabel.
  ///
  /// In en, this message translates to:
  /// **'Sodium (per 100g)'**
  String get ingredientFormSodiumLabel;

  /// No description provided for @ingredientFormSodiumSuffix.
  ///
  /// In en, this message translates to:
  /// **'g'**
  String get ingredientFormSodiumSuffix;

  /// No description provided for @ingredientFormFiberLabel.
  ///
  /// In en, this message translates to:
  /// **'Fiber (per 100g)'**
  String get ingredientFormFiberLabel;

  /// No description provided for @ingredientFormFiberSuffix.
  ///
  /// In en, this message translates to:
  /// **'g'**
  String get ingredientFormFiberSuffix;

  /// No description provided for @ingredientFormSugarLabel.
  ///
  /// In en, this message translates to:
  /// **'Sugar (per 100g)'**
  String get ingredientFormSugarLabel;

  /// No description provided for @ingredientFormSugarSuffix.
  ///
  /// In en, this message translates to:
  /// **'g'**
  String get ingredientFormSugarSuffix;

  /// No description provided for @ingredientFormFieldRequired.
  ///
  /// In en, this message translates to:
  /// **'{label} is required'**
  String ingredientFormFieldRequired(String label);

  /// No description provided for @ingredientFormFieldPositive.
  ///
  /// In en, this message translates to:
  /// **'{label} must be positive'**
  String ingredientFormFieldPositive(String label);

  /// No description provided for @ingredientFormFieldNonNegative.
  ///
  /// In en, this message translates to:
  /// **'{label} cannot be negative'**
  String ingredientFormFieldNonNegative(String label);

  /// No description provided for @mealListUnnamedMeal.
  ///
  /// In en, this message translates to:
  /// **'Meal · {date} {time}'**
  String mealListUnnamedMeal(String date, String time);

  /// No description provided for @foodPickerTitle.
  ///
  /// In en, this message translates to:
  /// **'Add foods'**
  String get foodPickerTitle;

  /// No description provided for @foodPickerSearchHint.
  ///
  /// In en, this message translates to:
  /// **'Search recipes and ingredients'**
  String get foodPickerSearchHint;

  /// No description provided for @foodPickerSectionRecipes.
  ///
  /// In en, this message translates to:
  /// **'Recipes'**
  String get foodPickerSectionRecipes;

  /// No description provided for @foodPickerSectionIngredients.
  ///
  /// In en, this message translates to:
  /// **'Single ingredients'**
  String get foodPickerSectionIngredients;

  /// No description provided for @foodPickerEmpty.
  ///
  /// In en, this message translates to:
  /// **'Nothing matches your search.'**
  String get foodPickerEmpty;

  /// No description provided for @foodPickerNoFoods.
  ///
  /// In en, this message translates to:
  /// **'No foods yet. Add an ingredient to get started — every ingredient can be logged on its own.'**
  String get foodPickerNoFoods;

  /// No description provided for @foodPickerNeedsAmount.
  ///
  /// In en, this message translates to:
  /// **'{name} needs an amount before you can save'**
  String foodPickerNeedsAmount(String name);

  /// No description provided for @foodPickerCaloriesCooked.
  ///
  /// In en, this message translates to:
  /// **'{portion} kcal for this portion · {per100g}/100g cooked'**
  String foodPickerCaloriesCooked(String portion, String per100g);

  /// No description provided for @mealListTotals.
  ///
  /// In en, this message translates to:
  /// **'{amount} g  ·  P {protein}  ·  C {carbs}  ·  F {fat}  ·  Fiber {fiber}'**
  String mealListTotals(
    String amount,
    String protein,
    String carbs,
    String fat,
    String fiber,
  );

  /// No description provided for @foodPickerDone.
  ///
  /// In en, this message translates to:
  /// **'Done'**
  String get foodPickerDone;

  /// No description provided for @mealFormSelectedSummary.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =0{No foods selected} =1{1 food selected} other{{count} foods selected}} · {calories} kcal'**
  String mealFormSelectedSummary(int count, String calories);

  /// No description provided for @mealFormChooseFoods.
  ///
  /// In en, this message translates to:
  /// **'Choose foods'**
  String get mealFormChooseFoods;

  /// No description provided for @ingredientDetailOwnFoodTitle.
  ///
  /// In en, this message translates to:
  /// **'Loggable on its own'**
  String get ingredientDetailOwnFoodTitle;

  /// No description provided for @ingredientDetailOwnFoodBody.
  ///
  /// In en, this message translates to:
  /// **'This ingredient has a matching food, so you can log it directly without making a recipe. Its nutrition is the per-100g values above.'**
  String get ingredientDetailOwnFoodBody;

  /// No description provided for @mealListAppBar.
  ///
  /// In en, this message translates to:
  /// **'Meals'**
  String get mealListAppBar;

  /// No description provided for @mealListManageBtn.
  ///
  /// In en, this message translates to:
  /// **'Manage Ingredients'**
  String get mealListManageBtn;

  /// No description provided for @emptyMealsTitle.
  ///
  /// In en, this message translates to:
  /// **'No meals yet'**
  String get emptyMealsTitle;

  /// No description provided for @emptyMealsBody.
  ///
  /// In en, this message translates to:
  /// **'Log your first meal to track calories and macros.'**
  String get emptyMealsBody;

  /// No description provided for @emptyMealsCta.
  ///
  /// In en, this message translates to:
  /// **'Log a meal'**
  String get emptyMealsCta;

  /// No description provided for @mealFormDeleteTitle.
  ///
  /// In en, this message translates to:
  /// **'Delete this meal?'**
  String get mealFormDeleteTitle;

  /// No description provided for @mealFormDeleteBody.
  ///
  /// In en, this message translates to:
  /// **'It will be removed from your log and your daily totals.'**
  String get mealFormDeleteBody;

  /// No description provided for @mealDeleted.
  ///
  /// In en, this message translates to:
  /// **'Meal \"{name}\" deleted'**
  String mealDeleted(String name);

  /// No description provided for @mealListFoodCount.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =0{no foods} =1{1 food} other{{count} foods}}'**
  String mealListFoodCount(num count);

  /// No description provided for @mealListCaloriesValue.
  ///
  /// In en, this message translates to:
  /// **'{calories} kcal'**
  String mealListCaloriesValue(String calories);

  /// No description provided for @mealListMacroFormat.
  ///
  /// In en, this message translates to:
  /// **'{grams}g  ·  {calories} kcal  ·  P {protein}g  ·  C {carbs}g  ·  F {fat}g'**
  String mealListMacroFormat(
    String grams,
    String calories,
    String protein,
    String carbs,
    String fat,
  );

  /// No description provided for @mealFormNewTitle.
  ///
  /// In en, this message translates to:
  /// **'New Meal'**
  String get mealFormNewTitle;

  /// No description provided for @mealFormEditTitle.
  ///
  /// In en, this message translates to:
  /// **'Edit Meal'**
  String get mealFormEditTitle;

  /// No description provided for @mealFormNameLabel.
  ///
  /// In en, this message translates to:
  /// **'Meal Name'**
  String get mealFormNameLabel;

  /// No description provided for @mealFormNameHint.
  ///
  /// In en, this message translates to:
  /// **'Optional'**
  String get mealFormNameHint;

  /// No description provided for @mealFormNameOptionalHint.
  ///
  /// In en, this message translates to:
  /// **'Leave empty and it will be labelled by its date'**
  String get mealFormNameOptionalHint;

  /// No description provided for @mealFormNameRequired.
  ///
  /// In en, this message translates to:
  /// **'Name is required'**
  String get mealFormNameRequired;

  /// No description provided for @mealFormDateTime.
  ///
  /// In en, this message translates to:
  /// **'Date & Time'**
  String get mealFormDateTime;

  /// No description provided for @mealFormIngredients.
  ///
  /// In en, this message translates to:
  /// **'Ingredients'**
  String get mealFormIngredients;

  /// No description provided for @mealFormNoIngredients.
  ///
  /// In en, this message translates to:
  /// **'No ingredients available. Add some first.'**
  String get mealFormNoIngredients;

  /// No description provided for @mealFormAddIngredient.
  ///
  /// In en, this message translates to:
  /// **'Add at least one ingredient with grams'**
  String get mealFormAddIngredient;

  /// No description provided for @foodListAppBar.
  ///
  /// In en, this message translates to:
  /// **'Recipes'**
  String get foodListAppBar;

  /// No description provided for @foodListPartCount.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =1{1 ingredient} other{{count} ingredients}}'**
  String foodListPartCount(int count);

  /// No description provided for @foodListUnresolved.
  ///
  /// In en, this message translates to:
  /// **'Ingredients missing — nutrition cannot be calculated'**
  String get foodListUnresolved;

  /// No description provided for @foodListCookedWeight.
  ///
  /// In en, this message translates to:
  /// **'Cooked weight {grams} g'**
  String foodListCookedWeight(String grams);

  /// No description provided for @foodListCreatedOn.
  ///
  /// In en, this message translates to:
  /// **'Created {date}'**
  String foodListCreatedOn(String date);

  /// No description provided for @foodArchived.
  ///
  /// In en, this message translates to:
  /// **'{name} archived'**
  String foodArchived(String name);

  /// No description provided for @emptyFoodsTitle.
  ///
  /// In en, this message translates to:
  /// **'No recipes yet'**
  String get emptyFoodsTitle;

  /// No description provided for @emptyFoodsBody.
  ///
  /// In en, this message translates to:
  /// **'Combine two or more ingredients into a food you can log in one go. Nutrition is worked out from the ingredients you add.'**
  String get emptyFoodsBody;

  /// No description provided for @emptyFoodsCta.
  ///
  /// In en, this message translates to:
  /// **'Create a recipe'**
  String get emptyFoodsCta;

  /// No description provided for @foodFormNewTitle.
  ///
  /// In en, this message translates to:
  /// **'New recipe'**
  String get foodFormNewTitle;

  /// No description provided for @foodFormEditTitle.
  ///
  /// In en, this message translates to:
  /// **'Edit recipe'**
  String get foodFormEditTitle;

  /// No description provided for @foodFormNameLabel.
  ///
  /// In en, this message translates to:
  /// **'Name'**
  String get foodFormNameLabel;

  /// No description provided for @foodFormNameHint.
  ///
  /// In en, this message translates to:
  /// **'e.g. Granola'**
  String get foodFormNameHint;

  /// No description provided for @foodFormNameRequired.
  ///
  /// In en, this message translates to:
  /// **'Name is required'**
  String get foodFormNameRequired;

  /// No description provided for @foodFormComposition.
  ///
  /// In en, this message translates to:
  /// **'Ingredients'**
  String get foodFormComposition;

  /// No description provided for @foodFormCompositionHint.
  ///
  /// In en, this message translates to:
  /// **'Amounts are how much of each ingredient goes in. They add up to the raw batch weight.'**
  String get foodFormCompositionHint;

  /// No description provided for @foodFormSearchPrompt.
  ///
  /// In en, this message translates to:
  /// **'Search an ingredient to add.'**
  String get foodFormSearchPrompt;

  /// No description provided for @foodFormNoMatches.
  ///
  /// In en, this message translates to:
  /// **'No ingredients match your search.'**
  String get foodFormNoMatches;

  /// No description provided for @foodFormCookedWeightLabel.
  ///
  /// In en, this message translates to:
  /// **'Final weight after cooking'**
  String get foodFormCookedWeightLabel;

  /// No description provided for @foodFormCookedWeightHint.
  ///
  /// In en, this message translates to:
  /// **'Raw total {raw} g. Cooking changes the weight, not the calories — per-100g is worked out from this weight.'**
  String foodFormCookedWeightHint(String raw);

  /// No description provided for @foodFormCookedWeightRequired.
  ///
  /// In en, this message translates to:
  /// **'Enter the final weight (greater than zero).'**
  String get foodFormCookedWeightRequired;

  /// No description provided for @foodFormCookedYield.
  ///
  /// In en, this message translates to:
  /// **'{percent}% of the raw weight'**
  String foodFormCookedYield(String percent);

  /// No description provided for @foodFormAddPart.
  ///
  /// In en, this message translates to:
  /// **'Add an ingredient'**
  String get foodFormAddPart;

  /// No description provided for @foodFormNoMoreParts.
  ///
  /// In en, this message translates to:
  /// **'No more ingredients to add.'**
  String get foodFormNoMoreParts;

  /// No description provided for @foodFormRemovePart.
  ///
  /// In en, this message translates to:
  /// **'Remove ingredient'**
  String get foodFormRemovePart;

  /// No description provided for @foodFormAmountLabel.
  ///
  /// In en, this message translates to:
  /// **'Amount'**
  String get foodFormAmountLabel;

  /// No description provided for @foodFormAmountPositive.
  ///
  /// In en, this message translates to:
  /// **'Amounts must be greater than zero.'**
  String get foodFormAmountPositive;

  /// No description provided for @foodFormNeedsParts.
  ///
  /// In en, this message translates to:
  /// **'Add at least one ingredient'**
  String get foodFormNeedsParts;

  /// No description provided for @foodFormPreview.
  ///
  /// In en, this message translates to:
  /// **'Nutrition per 100g'**
  String get foodFormPreview;

  /// No description provided for @foodFormPreviewCooked.
  ///
  /// In en, this message translates to:
  /// **'Nutrition per 100 g cooked'**
  String get foodFormPreviewCooked;

  /// No description provided for @foodFormPreviewEmpty.
  ///
  /// In en, this message translates to:
  /// **'Add an ingredient to see the nutrition.'**
  String get foodFormPreviewEmpty;

  /// No description provided for @foodFormPer100g.
  ///
  /// In en, this message translates to:
  /// **'Worked out from the amounts above.'**
  String get foodFormPer100g;

  /// No description provided for @foodFormRawToCooked.
  ///
  /// In en, this message translates to:
  /// **'Raw {raw} g → cooked {cooked} g'**
  String foodFormRawToCooked(String raw, String cooked);

  /// No description provided for @foodFormBatchCalories.
  ///
  /// In en, this message translates to:
  /// **'{calories} kcal in the whole batch'**
  String foodFormBatchCalories(String calories);

  /// No description provided for @foodFormBatchTotal.
  ///
  /// In en, this message translates to:
  /// **'Batch weighs {total}'**
  String foodFormBatchTotal(String total);

  /// No description provided for @foodFormSave.
  ///
  /// In en, this message translates to:
  /// **'Save recipe'**
  String get foodFormSave;

  /// No description provided for @foodFormDuplicate.
  ///
  /// In en, this message translates to:
  /// **'New batch from this recipe'**
  String get foodFormDuplicate;

  /// No description provided for @foodFormSaving.
  ///
  /// In en, this message translates to:
  /// **'Saving…'**
  String get foodFormSaving;

  /// No description provided for @mealFormFoods.
  ///
  /// In en, this message translates to:
  /// **'Foods'**
  String get mealFormFoods;

  /// No description provided for @mealFormNoFoods.
  ///
  /// In en, this message translates to:
  /// **'No foods available yet. Add ingredients first — each one becomes a food you can log on its own.'**
  String get mealFormNoFoods;

  /// No description provided for @mealFormAddFood.
  ///
  /// In en, this message translates to:
  /// **'Add at least one food with grams'**
  String get mealFormAddFood;

  /// No description provided for @mealFormFoodUnresolved.
  ///
  /// In en, this message translates to:
  /// **'One of the selected foods has ingredients that are missing, so its nutrition cannot be calculated. Sync or add those ingredients first.'**
  String get mealFormFoodUnresolved;

  /// No description provided for @mealFormFoodCalories.
  ///
  /// In en, this message translates to:
  /// **'{portion} kcal for this portion · {per100g}/100g'**
  String mealFormFoodCalories(String portion, String per100g);

  /// No description provided for @mealFormTotals.
  ///
  /// In en, this message translates to:
  /// **'Meal total'**
  String get mealFormTotals;

  /// No description provided for @mealItemEditorAmountLabel.
  ///
  /// In en, this message translates to:
  /// **'Amount'**
  String get mealItemEditorAmountLabel;

  /// No description provided for @mealFormGramsLabel.
  ///
  /// In en, this message translates to:
  /// **'g'**
  String get mealFormGramsLabel;

  /// No description provided for @mealFormSave.
  ///
  /// In en, this message translates to:
  /// **'Save'**
  String get mealFormSave;

  /// No description provided for @mealFormSaving.
  ///
  /// In en, this message translates to:
  /// **'Saving…'**
  String get mealFormSaving;

  /// No description provided for @plannerAppBar.
  ///
  /// In en, this message translates to:
  /// **'Daily Plan'**
  String get plannerAppBar;

  /// No description provided for @plannerToday.
  ///
  /// In en, this message translates to:
  /// **'Today'**
  String get plannerToday;

  /// No description provided for @plannerPreviousDay.
  ///
  /// In en, this message translates to:
  /// **'Previous day'**
  String get plannerPreviousDay;

  /// No description provided for @plannerNextDay.
  ///
  /// In en, this message translates to:
  /// **'Next day'**
  String get plannerNextDay;

  /// No description provided for @plannerAnytime.
  ///
  /// In en, this message translates to:
  /// **'Anytime'**
  String get plannerAnytime;

  /// No description provided for @plannerTimelineScheduled.
  ///
  /// In en, this message translates to:
  /// **'Scheduled'**
  String get plannerTimelineScheduled;

  /// No description provided for @emptyPlannerTitle.
  ///
  /// In en, this message translates to:
  /// **'No tasks for this day'**
  String get emptyPlannerTitle;

  /// No description provided for @emptyPlannerBody.
  ///
  /// In en, this message translates to:
  /// **'Add a task to plan your routine.'**
  String get emptyPlannerBody;

  /// No description provided for @emptyPlannerCta.
  ///
  /// In en, this message translates to:
  /// **'Add task'**
  String get emptyPlannerCta;

  /// No description provided for @plannerTaskLabel.
  ///
  /// In en, this message translates to:
  /// **'Task'**
  String get plannerTaskLabel;

  /// No description provided for @plannerTaskHint.
  ///
  /// In en, this message translates to:
  /// **'e.g. Morning run'**
  String get plannerTaskHint;

  /// No description provided for @plannerTaskRequired.
  ///
  /// In en, this message translates to:
  /// **'Title is required'**
  String get plannerTaskRequired;

  /// No description provided for @plannerTagsLabel.
  ///
  /// In en, this message translates to:
  /// **'Tags'**
  String get plannerTagsLabel;

  /// No description provided for @plannerTagsHint.
  ///
  /// In en, this message translates to:
  /// **'Add a tag, then press + (e.g. Work, Errand)'**
  String get plannerTagsHint;

  /// No description provided for @plannerTagsAdd.
  ///
  /// In en, this message translates to:
  /// **'Add tag'**
  String get plannerTagsAdd;

  /// No description provided for @plannerNotesLabel.
  ///
  /// In en, this message translates to:
  /// **'Notes'**
  String get plannerNotesLabel;

  /// No description provided for @plannerWorkoutLabel.
  ///
  /// In en, this message translates to:
  /// **'Workout (optional)'**
  String get plannerWorkoutLabel;

  /// No description provided for @plannerWorkoutHint.
  ///
  /// In en, this message translates to:
  /// **'Link a workout'**
  String get plannerWorkoutHint;

  /// No description provided for @plannerWorkoutNone.
  ///
  /// In en, this message translates to:
  /// **'No workout'**
  String get plannerWorkoutNone;

  /// No description provided for @plannerLinkedWorkout.
  ///
  /// In en, this message translates to:
  /// **'Open linked workout'**
  String get plannerLinkedWorkout;

  /// No description provided for @plannerDueDateNone.
  ///
  /// In en, this message translates to:
  /// **'No due date'**
  String get plannerDueDateNone;

  /// No description provided for @plannerDueDateClear.
  ///
  /// In en, this message translates to:
  /// **'Clear due date'**
  String get plannerDueDateClear;

  /// No description provided for @plannerDueTimeNone.
  ///
  /// In en, this message translates to:
  /// **'No due time'**
  String get plannerDueTimeNone;

  /// No description provided for @plannerDueTimeClear.
  ///
  /// In en, this message translates to:
  /// **'Clear due time'**
  String get plannerDueTimeClear;

  /// No description provided for @plannerStartTimeLabel.
  ///
  /// In en, this message translates to:
  /// **'Start time'**
  String get plannerStartTimeLabel;

  /// No description provided for @plannerEndTimeLabel.
  ///
  /// In en, this message translates to:
  /// **'End time'**
  String get plannerEndTimeLabel;

  /// No description provided for @plannerStartTimeNone.
  ///
  /// In en, this message translates to:
  /// **'No start time'**
  String get plannerStartTimeNone;

  /// No description provided for @plannerEndTimeNone.
  ///
  /// In en, this message translates to:
  /// **'No end time'**
  String get plannerEndTimeNone;

  /// No description provided for @plannerStartTimeClear.
  ///
  /// In en, this message translates to:
  /// **'Clear start time'**
  String get plannerStartTimeClear;

  /// No description provided for @plannerEndTimeClear.
  ///
  /// In en, this message translates to:
  /// **'Clear end time'**
  String get plannerEndTimeClear;

  /// No description provided for @plannerRepeatInvalid.
  ///
  /// In en, this message translates to:
  /// **'Check the repeat settings'**
  String get plannerRepeatInvalid;

  /// No description provided for @plannerAddTask.
  ///
  /// In en, this message translates to:
  /// **'New Task'**
  String get plannerAddTask;

  /// No description provided for @plannerEditTask.
  ///
  /// In en, this message translates to:
  /// **'Edit Task'**
  String get plannerEditTask;

  /// No description provided for @plannerEditScopeTitle.
  ///
  /// In en, this message translates to:
  /// **'Edit scope'**
  String get plannerEditScopeTitle;

  /// No description provided for @plannerDeleteScopeTitle.
  ///
  /// In en, this message translates to:
  /// **'Delete scope'**
  String get plannerDeleteScopeTitle;

  /// No description provided for @plannerScopeBody.
  ///
  /// In en, this message translates to:
  /// **'This task repeats. How would you like to proceed?'**
  String get plannerScopeBody;

  /// No description provided for @plannerScopeThis.
  ///
  /// In en, this message translates to:
  /// **'This one only'**
  String get plannerScopeThis;

  /// No description provided for @plannerScopeFollowing.
  ///
  /// In en, this message translates to:
  /// **'This and all following ones'**
  String get plannerScopeFollowing;

  /// No description provided for @plannerDeleted.
  ///
  /// In en, this message translates to:
  /// **'Task \"{title}\" deleted'**
  String plannerDeleted(String title);

  /// No description provided for @plannerCancelled.
  ///
  /// In en, this message translates to:
  /// **'Task \"{title}\" cancelled'**
  String plannerCancelled(String title);

  /// No description provided for @plannerCopyPrevious.
  ///
  /// In en, this message translates to:
  /// **'Copy from yesterday'**
  String get plannerCopyPrevious;

  /// No description provided for @plannerMoreActions.
  ///
  /// In en, this message translates to:
  /// **'More actions'**
  String get plannerMoreActions;

  /// No description provided for @plannerTaskCancelled.
  ///
  /// In en, this message translates to:
  /// **'Cancelled'**
  String get plannerTaskCancelled;

  /// No description provided for @plannerActionMarkDone.
  ///
  /// In en, this message translates to:
  /// **'Mark done'**
  String get plannerActionMarkDone;

  /// No description provided for @plannerActionCancelTask.
  ///
  /// In en, this message translates to:
  /// **'Mark cancelled'**
  String get plannerActionCancelTask;

  /// No description provided for @plannerActionReopen.
  ///
  /// In en, this message translates to:
  /// **'Reopen'**
  String get plannerActionReopen;

  /// No description provided for @plannerCarryOverLabel.
  ///
  /// In en, this message translates to:
  /// **'Carry over if not done'**
  String get plannerCarryOverLabel;

  /// No description provided for @plannerCarryOverHelp.
  ///
  /// In en, this message translates to:
  /// **'If the day ends and this task isn\'t done, it moves to today. Turn off to mark it cancelled instead.'**
  String get plannerCarryOverHelp;

  /// No description provided for @plannerTaskDetailAppBar.
  ///
  /// In en, this message translates to:
  /// **'Task details'**
  String get plannerTaskDetailAppBar;

  /// plannerDetailUpdatedAt
  ///
  /// In en, this message translates to:
  /// **'Created {date}'**
  String plannerDetailUpdatedAt(String date);

  /// plannerDetailDueDate
  ///
  /// In en, this message translates to:
  /// **'Due {date}'**
  String plannerDetailDueDate(String date);

  /// plannerDetailTimeRange
  ///
  /// In en, this message translates to:
  /// **'{start} – {end}'**
  String plannerDetailTimeRange(String start, String end);

  /// No description provided for @plannerDetailNotes.
  ///
  /// In en, this message translates to:
  /// **'Notes'**
  String get plannerDetailNotes;

  /// No description provided for @plannerDetailTags.
  ///
  /// In en, this message translates to:
  /// **'Tags'**
  String get plannerDetailTags;

  /// No description provided for @plannerDetailRepeats.
  ///
  /// In en, this message translates to:
  /// **'Repeat'**
  String get plannerDetailRepeats;

  /// No description provided for @plannerDetailLinkedWorkout.
  ///
  /// In en, this message translates to:
  /// **'Linked workout'**
  String get plannerDetailLinkedWorkout;

  /// No description provided for @plannerDetailEdit.
  ///
  /// In en, this message translates to:
  /// **'Edit task'**
  String get plannerDetailEdit;

  /// No description provided for @plannerDetailDelete.
  ///
  /// In en, this message translates to:
  /// **'Delete task'**
  String get plannerDetailDelete;

  /// No description provided for @plannerDetailDeleteTitle.
  ///
  /// In en, this message translates to:
  /// **'Delete task?'**
  String get plannerDetailDeleteTitle;

  /// plannerDetailDeleteBody
  ///
  /// In en, this message translates to:
  /// **'This deletes the task \"{title}\".'**
  String plannerDetailDeleteBody(String title);

  /// No description provided for @plannerRepeatSummaryDaily.
  ///
  /// In en, this message translates to:
  /// **'Every day'**
  String get plannerRepeatSummaryDaily;

  /// plannerRepeatSummaryWeekly
  ///
  /// In en, this message translates to:
  /// **'Every week on {days}'**
  String plannerRepeatSummaryWeekly(String days);

  /// plannerRepeatSummaryInterval
  ///
  /// In en, this message translates to:
  /// **'Every {count} days'**
  String plannerRepeatSummaryInterval(int count);

  /// plannerRepeatSummaryMonthly
  ///
  /// In en, this message translates to:
  /// **'Monthly on day {day}'**
  String plannerRepeatSummaryMonthly(int day);

  /// plannerRepeatSummaryEndsDate
  ///
  /// In en, this message translates to:
  /// **' · until {date}'**
  String plannerRepeatSummaryEndsDate(String date);

  /// plannerRepeatSummaryEndsCount
  ///
  /// In en, this message translates to:
  /// **' · {count} occurrences'**
  String plannerRepeatSummaryEndsCount(int count);

  /// No description provided for @plannerCopyConfirmTitle.
  ///
  /// In en, this message translates to:
  /// **'Copy pending tasks?'**
  String get plannerCopyConfirmTitle;

  /// No description provided for @plannerCopyConfirmBody.
  ///
  /// In en, this message translates to:
  /// **'{count} pending task from yesterday will be copied to today.'**
  String plannerCopyConfirmBody(int count);

  /// No description provided for @plannerCopyConfirmBody_plural.
  ///
  /// In en, this message translates to:
  /// **'{count} pending tasks from yesterday will be copied to today.'**
  String plannerCopyConfirmBody_plural(Object count);

  /// No description provided for @plannerRepeatLabel.
  ///
  /// In en, this message translates to:
  /// **'Repeat'**
  String get plannerRepeatLabel;

  /// No description provided for @plannerRepeatNone.
  ///
  /// In en, this message translates to:
  /// **'Does not repeat'**
  String get plannerRepeatNone;

  /// No description provided for @plannerRepeatDaily.
  ///
  /// In en, this message translates to:
  /// **'Daily'**
  String get plannerRepeatDaily;

  /// No description provided for @plannerRepeatWeekly.
  ///
  /// In en, this message translates to:
  /// **'Weekly'**
  String get plannerRepeatWeekly;

  /// No description provided for @plannerRepeatInterval.
  ///
  /// In en, this message translates to:
  /// **'Every N days'**
  String get plannerRepeatInterval;

  /// No description provided for @plannerRepeatMonthly.
  ///
  /// In en, this message translates to:
  /// **'Monthly'**
  String get plannerRepeatMonthly;

  /// No description provided for @plannerRepeatWeekdays.
  ///
  /// In en, this message translates to:
  /// **'Repeat on'**
  String get plannerRepeatWeekdays;

  /// No description provided for @plannerRepeatEvery.
  ///
  /// In en, this message translates to:
  /// **'Every'**
  String get plannerRepeatEvery;

  /// No description provided for @plannerRepeatDays.
  ///
  /// In en, this message translates to:
  /// **'days'**
  String get plannerRepeatDays;

  /// No description provided for @plannerRepeatMonthDay.
  ///
  /// In en, this message translates to:
  /// **'Day of month'**
  String get plannerRepeatMonthDay;

  /// No description provided for @plannerRepeatEnds.
  ///
  /// In en, this message translates to:
  /// **'Ends'**
  String get plannerRepeatEnds;

  /// No description provided for @plannerRepeatEndsNever.
  ///
  /// In en, this message translates to:
  /// **'Never'**
  String get plannerRepeatEndsNever;

  /// No description provided for @plannerRepeatEndsOnDate.
  ///
  /// In en, this message translates to:
  /// **'On date'**
  String get plannerRepeatEndsOnDate;

  /// No description provided for @plannerRepeatEndsAfter.
  ///
  /// In en, this message translates to:
  /// **'After'**
  String get plannerRepeatEndsAfter;

  /// No description provided for @plannerRepeatOccurrences.
  ///
  /// In en, this message translates to:
  /// **'occurrences'**
  String get plannerRepeatOccurrences;

  /// No description provided for @notesAppBar.
  ///
  /// In en, this message translates to:
  /// **'Notes'**
  String get notesAppBar;

  /// No description provided for @notesEmptyTitle.
  ///
  /// In en, this message translates to:
  /// **'No notes yet'**
  String get notesEmptyTitle;

  /// No description provided for @notesEmptyBody.
  ///
  /// In en, this message translates to:
  /// **'Capture anything on your mind — routines, recipes, lessons from a workout. Notes are private to this device.'**
  String get notesEmptyBody;

  /// No description provided for @notesFab.
  ///
  /// In en, this message translates to:
  /// **'New note'**
  String get notesFab;

  /// No description provided for @notesEditorNewTitle.
  ///
  /// In en, this message translates to:
  /// **'New Note'**
  String get notesEditorNewTitle;

  /// No description provided for @notesEditorEditTitle.
  ///
  /// In en, this message translates to:
  /// **'Edit Note'**
  String get notesEditorEditTitle;

  /// No description provided for @notesTitleLabel.
  ///
  /// In en, this message translates to:
  /// **'Title'**
  String get notesTitleLabel;

  /// No description provided for @notesBodyLabel.
  ///
  /// In en, this message translates to:
  /// **'Note'**
  String get notesBodyLabel;

  /// No description provided for @notesBodyPreviewTooltip.
  ///
  /// In en, this message translates to:
  /// **'Preview'**
  String get notesBodyPreviewTooltip;

  /// No description provided for @notesBodyEditTooltip.
  ///
  /// In en, this message translates to:
  /// **'Edit'**
  String get notesBodyEditTooltip;

  /// No description provided for @notesToolbarBold.
  ///
  /// In en, this message translates to:
  /// **'Bold'**
  String get notesToolbarBold;

  /// No description provided for @notesToolbarItalic.
  ///
  /// In en, this message translates to:
  /// **'Italic'**
  String get notesToolbarItalic;

  /// No description provided for @notesToolbarHeading.
  ///
  /// In en, this message translates to:
  /// **'Heading'**
  String get notesToolbarHeading;

  /// No description provided for @notesToolbarList.
  ///
  /// In en, this message translates to:
  /// **'List'**
  String get notesToolbarList;

  /// No description provided for @notesTitleRequired.
  ///
  /// In en, this message translates to:
  /// **'Title is required'**
  String get notesTitleRequired;

  /// No description provided for @notesSave.
  ///
  /// In en, this message translates to:
  /// **'Save'**
  String get notesSave;

  /// No description provided for @notesEditing.
  ///
  /// In en, this message translates to:
  /// **'Saving…'**
  String get notesEditing;

  /// No description provided for @notesDelete.
  ///
  /// In en, this message translates to:
  /// **'Delete note'**
  String get notesDelete;

  /// No description provided for @notesDeleteConfirmTitle.
  ///
  /// In en, this message translates to:
  /// **'Delete note?'**
  String get notesDeleteConfirmTitle;

  /// No description provided for @notesDeleteConfirmBody.
  ///
  /// In en, this message translates to:
  /// **'“{title}” will be permanently deleted. This can’t be undone.'**
  String notesDeleteConfirmBody(Object title);

  /// No description provided for @notesVoiceRecord.
  ///
  /// In en, this message translates to:
  /// **'Add voice note'**
  String get notesVoiceRecord;

  /// No description provided for @notesVoiceRecording.
  ///
  /// In en, this message translates to:
  /// **'Recording {elapsed}'**
  String notesVoiceRecording(String elapsed);

  /// No description provided for @notesVoiceStopPlayback.
  ///
  /// In en, this message translates to:
  /// **'Stop playback'**
  String get notesVoiceStopPlayback;

  /// No description provided for @notesVoicePlay.
  ///
  /// In en, this message translates to:
  /// **'Play'**
  String get notesVoicePlay;

  /// No description provided for @notesVoiceRemove.
  ///
  /// In en, this message translates to:
  /// **'Remove voice note'**
  String get notesVoiceRemove;

  /// No description provided for @notesVoicePermissionDenied.
  ///
  /// In en, this message translates to:
  /// **'Microphone permission is required to record voice notes.'**
  String get notesVoicePermissionDenied;

  /// No description provided for @notesVoiceNone.
  ///
  /// In en, this message translates to:
  /// **'No voice notes yet'**
  String get notesVoiceNone;

  /// No description provided for @notesVoiceClipLabel.
  ///
  /// In en, this message translates to:
  /// **'Clip {index}'**
  String notesVoiceClipLabel(int index);

  /// No description provided for @notesVoiceCount.
  ///
  /// In en, this message translates to:
  /// **'{count} voice note'**
  String notesVoiceCount(int count);

  /// No description provided for @notesVoiceCount_plural.
  ///
  /// In en, this message translates to:
  /// **'{count} voice notes'**
  String notesVoiceCount_plural(Object count);

  /// No description provided for @settingsAppBar.
  ///
  /// In en, this message translates to:
  /// **'Settings'**
  String get settingsAppBar;

  /// No description provided for @settingsProfile.
  ///
  /// In en, this message translates to:
  /// **'Profile'**
  String get settingsProfile;

  /// No description provided for @settingsAgeLabel.
  ///
  /// In en, this message translates to:
  /// **'Age (years)'**
  String get settingsAgeLabel;

  /// No description provided for @settingsAgeInvalid.
  ///
  /// In en, this message translates to:
  /// **'Enter an age between 0 and 120'**
  String get settingsAgeInvalid;

  /// No description provided for @settingsAppearance.
  ///
  /// In en, this message translates to:
  /// **'Appearance'**
  String get settingsAppearance;

  /// No description provided for @settingsThemeSystem.
  ///
  /// In en, this message translates to:
  /// **'System'**
  String get settingsThemeSystem;

  /// No description provided for @settingsThemeLight.
  ///
  /// In en, this message translates to:
  /// **'Light'**
  String get settingsThemeLight;

  /// No description provided for @settingsThemeDark.
  ///
  /// In en, this message translates to:
  /// **'Dark'**
  String get settingsThemeDark;

  /// No description provided for @settingsDarkPalette.
  ///
  /// In en, this message translates to:
  /// **'Dark palette'**
  String get settingsDarkPalette;

  /// No description provided for @settingsLightPalette.
  ///
  /// In en, this message translates to:
  /// **'Light palette'**
  String get settingsLightPalette;

  /// No description provided for @settingsPaletteDefault.
  ///
  /// In en, this message translates to:
  /// **'Default'**
  String get settingsPaletteDefault;

  /// No description provided for @settingsLanguage.
  ///
  /// In en, this message translates to:
  /// **'Language'**
  String get settingsLanguage;

  /// No description provided for @settingsLangEn.
  ///
  /// In en, this message translates to:
  /// **'English'**
  String get settingsLangEn;

  /// No description provided for @settingsLangFr.
  ///
  /// In en, this message translates to:
  /// **'Français'**
  String get settingsLangFr;

  /// No description provided for @settingsLangEs.
  ///
  /// In en, this message translates to:
  /// **'Español'**
  String get settingsLangEs;

  /// No description provided for @settingsLangSystem.
  ///
  /// In en, this message translates to:
  /// **'System'**
  String get settingsLangSystem;

  /// No description provided for @settingsProfileSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Age, gender, activity and goals'**
  String get settingsProfileSubtitle;

  /// No description provided for @settingsNotificationsSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Task reminders and rest alarm'**
  String get settingsNotificationsSubtitle;

  /// No description provided for @settingsAppearanceLanguage.
  ///
  /// In en, this message translates to:
  /// **'Appearance & Language'**
  String get settingsAppearanceLanguage;

  /// No description provided for @settingsAppearanceLanguageSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Theme and app language'**
  String get settingsAppearanceLanguageSubtitle;

  /// No description provided for @settingsBodyWeightGoal.
  ///
  /// In en, this message translates to:
  /// **'Body weight goal'**
  String get settingsBodyWeightGoal;

  /// No description provided for @settingsGoalLose.
  ///
  /// In en, this message translates to:
  /// **'Lose weight'**
  String get settingsGoalLose;

  /// No description provided for @settingsGoalMaintain.
  ///
  /// In en, this message translates to:
  /// **'Maintain weight'**
  String get settingsGoalMaintain;

  /// No description provided for @settingsGoalGain.
  ///
  /// In en, this message translates to:
  /// **'Gain weight'**
  String get settingsGoalGain;

  /// No description provided for @settingsGender.
  ///
  /// In en, this message translates to:
  /// **'Gender'**
  String get settingsGender;

  /// No description provided for @settingsGenderMale.
  ///
  /// In en, this message translates to:
  /// **'Male'**
  String get settingsGenderMale;

  /// No description provided for @settingsGenderFemale.
  ///
  /// In en, this message translates to:
  /// **'Female'**
  String get settingsGenderFemale;

  /// No description provided for @settingsActivityLevel.
  ///
  /// In en, this message translates to:
  /// **'Activity level'**
  String get settingsActivityLevel;

  /// No description provided for @settingsActivitySedentary.
  ///
  /// In en, this message translates to:
  /// **'Sedentary'**
  String get settingsActivitySedentary;

  /// No description provided for @settingsActivityLight.
  ///
  /// In en, this message translates to:
  /// **'Light'**
  String get settingsActivityLight;

  /// No description provided for @settingsActivityModerate.
  ///
  /// In en, this message translates to:
  /// **'Moderate'**
  String get settingsActivityModerate;

  /// No description provided for @settingsActivityActive.
  ///
  /// In en, this message translates to:
  /// **'Active'**
  String get settingsActivityActive;

  /// No description provided for @settingsActivityVeryActive.
  ///
  /// In en, this message translates to:
  /// **'Very active'**
  String get settingsActivityVeryActive;

  /// No description provided for @settingsTrackBodyFat.
  ///
  /// In en, this message translates to:
  /// **'Track body fat'**
  String get settingsTrackBodyFat;

  /// No description provided for @settingsBodyFatLabel.
  ///
  /// In en, this message translates to:
  /// **'Body fat (%)'**
  String get settingsBodyFatLabel;

  /// No description provided for @settingsBodyFatInvalid.
  ///
  /// In en, this message translates to:
  /// **'Enter a body fat percentage between 0 and 70'**
  String get settingsBodyFatInvalid;

  /// No description provided for @settingsNotifications.
  ///
  /// In en, this message translates to:
  /// **'Notifications'**
  String get settingsNotifications;

  /// No description provided for @settingsPlannerNotifications.
  ///
  /// In en, this message translates to:
  /// **'Task reminders'**
  String get settingsPlannerNotifications;

  /// No description provided for @settingsPlannerNotificationsSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Notify me about planner tasks with a due time.'**
  String get settingsPlannerNotificationsSubtitle;

  /// No description provided for @settingsRestAlarmSound.
  ///
  /// In en, this message translates to:
  /// **'Rest alarm sound'**
  String get settingsRestAlarmSound;

  /// No description provided for @settingsRestAlarmVibration.
  ///
  /// In en, this message translates to:
  /// **'Rest alarm vibration'**
  String get settingsRestAlarmVibration;

  /// No description provided for @settingsData.
  ///
  /// In en, this message translates to:
  /// **'Data'**
  String get settingsData;

  /// No description provided for @settingsResetData.
  ///
  /// In en, this message translates to:
  /// **'Reset all data'**
  String get settingsResetData;

  /// No description provided for @settingsAdvanced.
  ///
  /// In en, this message translates to:
  /// **'Advanced'**
  String get settingsAdvanced;

  /// No description provided for @settingsAdvancedSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Planner horizon, calorie adjustment, timers'**
  String get settingsAdvancedSubtitle;

  /// No description provided for @settingsPlannerHorizonLabel.
  ///
  /// In en, this message translates to:
  /// **'Planner look-ahead (days)'**
  String get settingsPlannerHorizonLabel;

  /// No description provided for @settingsPhasesLabel.
  ///
  /// In en, this message translates to:
  /// **'Phase'**
  String get settingsPhasesLabel;

  /// No description provided for @settingsPhasesHelp.
  ///
  /// In en, this message translates to:
  /// **'Your calorie and macro targets follow the phase you pick. Each phase keeps its own settings.'**
  String get settingsPhasesHelp;

  /// No description provided for @settingsPhaseProteinLabel.
  ///
  /// In en, this message translates to:
  /// **'Protein (g per kg bodyweight)'**
  String get settingsPhaseProteinLabel;

  /// No description provided for @settingsPhaseProteinHelp.
  ///
  /// In en, this message translates to:
  /// **'Body weight times this number gives your daily protein target.'**
  String get settingsPhaseProteinHelp;

  /// No description provided for @settingsPhaseFatLabel.
  ///
  /// In en, this message translates to:
  /// **'Fat (% of calories)'**
  String get settingsPhaseFatLabel;

  /// No description provided for @settingsPhaseFatHelp.
  ///
  /// In en, this message translates to:
  /// **'Share of your calorie target spent on fat. Carbs get whatever is left.'**
  String get settingsPhaseFatHelp;

  /// No description provided for @settingsPhaseFiberLabel.
  ///
  /// In en, this message translates to:
  /// **'Fiber (g)'**
  String get settingsPhaseFiberLabel;

  /// No description provided for @settingsPhaseFiberHelp.
  ///
  /// In en, this message translates to:
  /// **'Daily fiber target for this phase.'**
  String get settingsPhaseFiberHelp;

  /// No description provided for @settingsSetActiveGoal.
  ///
  /// In en, this message translates to:
  /// **'Set as active goal'**
  String get settingsSetActiveGoal;

  /// No description provided for @settingsActiveGoalLabel.
  ///
  /// In en, this message translates to:
  /// **'Active goal'**
  String get settingsActiveGoalLabel;

  /// No description provided for @settingsMacrosExceedWarning.
  ///
  /// In en, this message translates to:
  /// **'Protein and fat use more calories than your target, so carbs are set to 0.'**
  String get settingsMacrosExceedWarning;

  /// No description provided for @settingsBmrLabel.
  ///
  /// In en, this message translates to:
  /// **'BMR'**
  String get settingsBmrLabel;

  /// No description provided for @settingsTdeeLabel.
  ///
  /// In en, this message translates to:
  /// **'TDEE'**
  String get settingsTdeeLabel;

  /// No description provided for @settingsEstimatedSuffix.
  ///
  /// In en, this message translates to:
  /// **'estimated'**
  String get settingsEstimatedSuffix;

  /// No description provided for @settingsCalorieAdjustmentLabel.
  ///
  /// In en, this message translates to:
  /// **'Calorie goal adjustment (kcal)'**
  String get settingsCalorieAdjustmentLabel;

  /// No description provided for @settingsDefaultRestLabel.
  ///
  /// In en, this message translates to:
  /// **'Default rest between sets (min)'**
  String get settingsDefaultRestLabel;

  /// No description provided for @settingsReminderLeadLabel.
  ///
  /// In en, this message translates to:
  /// **'Pre-reminder lead (min)'**
  String get settingsReminderLeadLabel;

  /// No description provided for @settingsUntimedReminderLabel.
  ///
  /// In en, this message translates to:
  /// **'Untimed default (min)'**
  String get settingsUntimedReminderLabel;

  /// No description provided for @settingsApiTimeoutLabel.
  ///
  /// In en, this message translates to:
  /// **'Sync request timeout (s)'**
  String get settingsApiTimeoutLabel;

  /// No description provided for @settingsPlannerHorizonHelp.
  ///
  /// In en, this message translates to:
  /// **'How many days ahead recurring tasks are pre-created in the planner.'**
  String get settingsPlannerHorizonHelp;

  /// No description provided for @settingsCalorieAdjustmentHelp.
  ///
  /// In en, this message translates to:
  /// **'kcal added to your daily target for this phase. Negative creates a deficit, positive a surplus.'**
  String get settingsCalorieAdjustmentHelp;

  /// No description provided for @settingsDefaultRestHelp.
  ///
  /// In en, this message translates to:
  /// **'Prefills the rest field when adding a new set to a workout. Leave blank for none.'**
  String get settingsDefaultRestHelp;

  /// No description provided for @settingsReminderLeadHelp.
  ///
  /// In en, this message translates to:
  /// **'Minutes before a task\'s start time when the advance notification fires.'**
  String get settingsReminderLeadHelp;

  /// No description provided for @settingsUntimedReminderHelp.
  ///
  /// In en, this message translates to:
  /// **'Time of day for untimed task reminders, as minutes after midnight (540 = 09:00).'**
  String get settingsUntimedReminderHelp;

  /// No description provided for @settingsApiTimeoutHelp.
  ///
  /// In en, this message translates to:
  /// **'How long sync requests wait for the server before giving up.'**
  String get settingsApiTimeoutHelp;

  /// No description provided for @settingsValueInvalid.
  ///
  /// In en, this message translates to:
  /// **'Enter a valid non-negative number.'**
  String get settingsValueInvalid;

  /// No description provided for @settingsResetDataSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Erase all workouts, meals, metrics, planner tasks and notes, and restore default settings.'**
  String get settingsResetDataSubtitle;

  /// No description provided for @settingsResetDataConfirmTitle.
  ///
  /// In en, this message translates to:
  /// **'Reset all data?'**
  String get settingsResetDataConfirmTitle;

  /// No description provided for @settingsResetDataConfirmBody.
  ///
  /// In en, this message translates to:
  /// **'This permanently deletes all of your data and resets your settings. This cannot be undone.'**
  String get settingsResetDataConfirmBody;

  /// No description provided for @settingsResetDataConfirmAction.
  ///
  /// In en, this message translates to:
  /// **'Delete everything'**
  String get settingsResetDataConfirmAction;

  /// No description provided for @taskReminderDueSoon.
  ///
  /// In en, this message translates to:
  /// **'Due in 30 minutes'**
  String get taskReminderDueSoon;

  /// No description provided for @taskReminderDueNow.
  ///
  /// In en, this message translates to:
  /// **'Due now'**
  String get taskReminderDueNow;

  /// No description provided for @statusCompleted.
  ///
  /// In en, this message translates to:
  /// **'Completed'**
  String get statusCompleted;

  /// No description provided for @statusActive.
  ///
  /// In en, this message translates to:
  /// **'Active'**
  String get statusActive;

  /// No description provided for @statusPending.
  ///
  /// In en, this message translates to:
  /// **'Pending'**
  String get statusPending;

  /// No description provided for @exerciseTypeWeightlifting.
  ///
  /// In en, this message translates to:
  /// **'Weightlifting'**
  String get exerciseTypeWeightlifting;

  /// No description provided for @exerciseTypeCardio.
  ///
  /// In en, this message translates to:
  /// **'Cardio'**
  String get exerciseTypeCardio;

  /// No description provided for @commonCancel.
  ///
  /// In en, this message translates to:
  /// **'Cancel'**
  String get commonCancel;

  /// No description provided for @commonAlsoDeleted.
  ///
  /// In en, this message translates to:
  /// **'Also deleted'**
  String get commonAlsoDeleted;

  /// No description provided for @commonDeleteTitle.
  ///
  /// In en, this message translates to:
  /// **'Delete {item}?'**
  String commonDeleteTitle(String item);

  /// No description provided for @commonDeleted.
  ///
  /// In en, this message translates to:
  /// **'{item} deleted'**
  String commonDeleted(String item);

  /// No description provided for @commonContinue.
  ///
  /// In en, this message translates to:
  /// **'Continue'**
  String get commonContinue;

  /// No description provided for @commonSave.
  ///
  /// In en, this message translates to:
  /// **'Save'**
  String get commonSave;

  /// No description provided for @commonEdit.
  ///
  /// In en, this message translates to:
  /// **'Edit'**
  String get commonEdit;

  /// No description provided for @commonUndo.
  ///
  /// In en, this message translates to:
  /// **'Undo'**
  String get commonUndo;

  /// No description provided for @commonOk.
  ///
  /// In en, this message translates to:
  /// **'OK'**
  String get commonOk;

  /// No description provided for @commonSaving.
  ///
  /// In en, this message translates to:
  /// **'Saving…'**
  String get commonSaving;

  /// No description provided for @commonSearch.
  ///
  /// In en, this message translates to:
  /// **'Search'**
  String get commonSearch;

  /// No description provided for @errorWithMessage.
  ///
  /// In en, this message translates to:
  /// **'Error: {message}'**
  String errorWithMessage(String message);

  /// No description provided for @errorLoadingResource.
  ///
  /// In en, this message translates to:
  /// **'Error loading {resource}: {message}'**
  String errorLoadingResource(String resource, String message);

  /// No description provided for @macroGrams.
  ///
  /// In en, this message translates to:
  /// **'{value}g'**
  String macroGrams(String value);

  /// No description provided for @macroKcal.
  ///
  /// In en, this message translates to:
  /// **'{value} kcal'**
  String macroKcal(String value);

  /// No description provided for @ingredientMacroRow.
  ///
  /// In en, this message translates to:
  /// **'{grams}g  ·  {calories} kcal  ·  P {protein}g  ·  C {carbs}g  ·  F {fat}g'**
  String ingredientMacroRow(
    String grams,
    String calories,
    String protein,
    String carbs,
    String fat,
  );

  /// No description provided for @ingredientNutrientSodium.
  ///
  /// In en, this message translates to:
  /// **'Na {value}g'**
  String ingredientNutrientSodium(String value);

  /// No description provided for @ingredientNutrientFiber.
  ///
  /// In en, this message translates to:
  /// **'Fiber {value}g'**
  String ingredientNutrientFiber(String value);

  /// No description provided for @ingredientNutrientSugar.
  ///
  /// In en, this message translates to:
  /// **'Sugar {value}g'**
  String ingredientNutrientSugar(String value);

  /// No description provided for @ingredientFormBrandLabel.
  ///
  /// In en, this message translates to:
  /// **'Brand'**
  String get ingredientFormBrandLabel;

  /// No description provided for @ingredientFormBarcodeLabel.
  ///
  /// In en, this message translates to:
  /// **'Barcode'**
  String get ingredientFormBarcodeLabel;

  /// No description provided for @ingredientFormScanTile.
  ///
  /// In en, this message translates to:
  /// **'Scan barcode'**
  String get ingredientFormScanTile;

  /// No description provided for @ingredientFormScanning.
  ///
  /// In en, this message translates to:
  /// **'Scanning…'**
  String get ingredientFormScanning;

  /// No description provided for @ingredientFormPicturesSection.
  ///
  /// In en, this message translates to:
  /// **'Pictures'**
  String get ingredientFormPicturesSection;

  /// No description provided for @ingredientFormAddPicture.
  ///
  /// In en, this message translates to:
  /// **'Add picture'**
  String get ingredientFormAddPicture;

  /// No description provided for @ingredientDetailPricesTitle.
  ///
  /// In en, this message translates to:
  /// **'Prices'**
  String get ingredientDetailPricesTitle;

  /// No description provided for @ingredientDetailNoPrices.
  ///
  /// In en, this message translates to:
  /// **'No prices recorded yet.'**
  String get ingredientDetailNoPrices;

  /// No description provided for @ingredientDetailCostPerKg.
  ///
  /// In en, this message translates to:
  /// **'{value} /kg'**
  String ingredientDetailCostPerKg(String value);

  /// No description provided for @ingredientPriceAdd.
  ///
  /// In en, this message translates to:
  /// **'Add price'**
  String get ingredientPriceAdd;

  /// No description provided for @ingredientPriceEdit.
  ///
  /// In en, this message translates to:
  /// **'Edit price'**
  String get ingredientPriceEdit;

  /// No description provided for @ingredientPriceStoreLabel.
  ///
  /// In en, this message translates to:
  /// **'Store'**
  String get ingredientPriceStoreLabel;

  /// No description provided for @ingredientPriceAmountLabel.
  ///
  /// In en, this message translates to:
  /// **'Price'**
  String get ingredientPriceAmountLabel;

  /// No description provided for @ingredientPriceGramsLabel.
  ///
  /// In en, this message translates to:
  /// **'Package size'**
  String get ingredientPriceGramsLabel;

  /// No description provided for @ingredientPriceSourceUrlLabel.
  ///
  /// In en, this message translates to:
  /// **'Source URL (optional)'**
  String get ingredientPriceSourceUrlLabel;

  /// No description provided for @ingredientPriceHistoryTitle.
  ///
  /// In en, this message translates to:
  /// **'Price history'**
  String get ingredientPriceHistoryTitle;

  /// No description provided for @ingredientDetailManageStores.
  ///
  /// In en, this message translates to:
  /// **'Manage stores'**
  String get ingredientDetailManageStores;

  /// No description provided for @storeManagerTitle.
  ///
  /// In en, this message translates to:
  /// **'Stores'**
  String get storeManagerTitle;

  /// No description provided for @storeManagerEmpty.
  ///
  /// In en, this message translates to:
  /// **'No stores yet. Add one to start tracking prices.'**
  String get storeManagerEmpty;

  /// No description provided for @storeManagerAddTile.
  ///
  /// In en, this message translates to:
  /// **'Add store'**
  String get storeManagerAddTile;

  /// No description provided for @storeNameLabel.
  ///
  /// In en, this message translates to:
  /// **'Store name'**
  String get storeNameLabel;

  /// No description provided for @storeNameRequired.
  ///
  /// In en, this message translates to:
  /// **'Name is required'**
  String get storeNameRequired;

  /// No description provided for @settingsFxAutoRefresh.
  ///
  /// In en, this message translates to:
  /// **'Auto-refresh rates'**
  String get settingsFxAutoRefresh;

  /// No description provided for @settingsFxAutoRefreshSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Fetches exchange rates in the background'**
  String get settingsFxAutoRefreshSubtitle;

  /// No description provided for @settingsFxRefreshInterval.
  ///
  /// In en, this message translates to:
  /// **'Refresh interval'**
  String get settingsFxRefreshInterval;

  /// No description provided for @settingsSyncServer.
  ///
  /// In en, this message translates to:
  /// **'Sync server'**
  String get settingsSyncServer;

  /// No description provided for @settingsSyncServerHint.
  ///
  /// In en, this message translates to:
  /// **'Point this at your sync server to pull exercises, ingredients and currencies. Leave empty to disable sync.'**
  String get settingsSyncServerHint;

  /// No description provided for @syncExercisesTooltip.
  ///
  /// In en, this message translates to:
  /// **'Sync exercises'**
  String get syncExercisesTooltip;

  /// No description provided for @syncIngredientsTooltip.
  ///
  /// In en, this message translates to:
  /// **'Sync ingredients'**
  String get syncIngredientsTooltip;

  /// No description provided for @syncPushIngredientTooltip.
  ///
  /// In en, this message translates to:
  /// **'Push to shared catalogue'**
  String get syncPushIngredientTooltip;

  /// No description provided for @syncServerNotConfigured.
  ///
  /// In en, this message translates to:
  /// **'Sync server URL is not configured'**
  String get syncServerNotConfigured;

  /// No description provided for @syncAll.
  ///
  /// In en, this message translates to:
  /// **'Sync all'**
  String get syncAll;

  /// No description provided for @syncSelect.
  ///
  /// In en, this message translates to:
  /// **'Select…'**
  String get syncSelect;

  /// No description provided for @selectServerExercises.
  ///
  /// In en, this message translates to:
  /// **'Select server exercises'**
  String get selectServerExercises;

  /// No description provided for @exerciseImportFromServer.
  ///
  /// In en, this message translates to:
  /// **'Import from server…'**
  String get exerciseImportFromServer;

  /// No description provided for @exerciseRemoveFromPhone.
  ///
  /// In en, this message translates to:
  /// **'Remove from phone…'**
  String get exerciseRemoveFromPhone;

  /// No description provided for @exerciseRemoveTitle.
  ///
  /// In en, this message translates to:
  /// **'Remove from phone'**
  String get exerciseRemoveTitle;

  /// No description provided for @exerciseRemoveNothing.
  ///
  /// In en, this message translates to:
  /// **'Nothing to remove: every exercise here is used by a workout or template.'**
  String get exerciseRemoveNothing;

  /// No description provided for @exerciseRemoveUnused.
  ///
  /// In en, this message translates to:
  /// **'Remove unused exercises'**
  String get exerciseRemoveUnused;

  /// No description provided for @exerciseRemoveUnusedConfirm.
  ///
  /// In en, this message translates to:
  /// **'Remove {count} exercises you have not used in any workout or template? They stay on the server and can be imported again.'**
  String exerciseRemoveUnusedConfirm(int count);

  /// No description provided for @exerciseUsedInTemplate.
  ///
  /// In en, this message translates to:
  /// **'Used in a workout template. Remove it from the template first.'**
  String get exerciseUsedInTemplate;

  /// No description provided for @exerciseRemovedCount.
  ///
  /// In en, this message translates to:
  /// **'Removed from phone: {count}. They stay on the server.'**
  String exerciseRemovedCount(int count);

  /// No description provided for @selectServerIngredients.
  ///
  /// In en, this message translates to:
  /// **'Select server ingredients'**
  String get selectServerIngredients;

  /// No description provided for @syncNothingNew.
  ///
  /// In en, this message translates to:
  /// **'Nothing new on the server — everything is already imported'**
  String get syncNothingNew;

  /// No description provided for @ingredientListSearchHint.
  ///
  /// In en, this message translates to:
  /// **'Search ingredients'**
  String get ingredientListSearchHint;

  /// No description provided for @refreshList.
  ///
  /// In en, this message translates to:
  /// **'Refresh list'**
  String get refreshList;

  /// No description provided for @syncServerUnreachable.
  ///
  /// In en, this message translates to:
  /// **'Server not reachable — check the URL/key or increase the timeout in Settings'**
  String get syncServerUnreachable;

  /// No description provided for @pushAllDataTooltip.
  ///
  /// In en, this message translates to:
  /// **'Upload all local data to the server (one-way)'**
  String get pushAllDataTooltip;

  /// No description provided for @exportServerTooltip.
  ///
  /// In en, this message translates to:
  /// **'Upload a full backup of your local data to the server'**
  String get exportServerTooltip;

  /// No description provided for @importServerTooltip.
  ///
  /// In en, this message translates to:
  /// **'Replace your local data with the server\'s copy'**
  String get importServerTooltip;

  /// No description provided for @importFailed.
  ///
  /// In en, this message translates to:
  /// **'Import failed'**
  String get importFailed;

  /// No description provided for @exportFailed.
  ///
  /// In en, this message translates to:
  /// **'Export failed'**
  String get exportFailed;

  /// No description provided for @settingsPlanner.
  ///
  /// In en, this message translates to:
  /// **'Planner'**
  String get settingsPlanner;

  /// No description provided for @settingsPlannerSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Workouts, tasks and goals'**
  String get settingsPlannerSubtitle;

  /// No description provided for @settingsNutrition.
  ///
  /// In en, this message translates to:
  /// **'Nutrition'**
  String get settingsNutrition;

  /// No description provided for @settingsNutritionSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Units and calorie targets'**
  String get settingsNutritionSubtitle;

  /// No description provided for @settingsBudgetCurrencySubtitle.
  ///
  /// In en, this message translates to:
  /// **'Base currency and exchange rates'**
  String get settingsBudgetCurrencySubtitle;

  /// No description provided for @settingsUnits.
  ///
  /// In en, this message translates to:
  /// **'Units'**
  String get settingsUnits;

  /// No description provided for @settingsWeightUnitLabel.
  ///
  /// In en, this message translates to:
  /// **'Weight'**
  String get settingsWeightUnitLabel;

  /// No description provided for @settingsLengthUnitLabel.
  ///
  /// In en, this message translates to:
  /// **'Height'**
  String get settingsLengthUnitLabel;

  /// No description provided for @settingsExportDb.
  ///
  /// In en, this message translates to:
  /// **'Export backup'**
  String get settingsExportDb;

  /// No description provided for @settingsExportDbSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Share a compressed JSON backup of all your data'**
  String get settingsExportDbSubtitle;

  /// No description provided for @settingsReplayPrefillLabel.
  ///
  /// In en, this message translates to:
  /// **'When replaying a workout, prefill sets from'**
  String get settingsReplayPrefillLabel;

  /// No description provided for @settingsReplayPrefillActuals.
  ///
  /// In en, this message translates to:
  /// **'Previous actuals'**
  String get settingsReplayPrefillActuals;

  /// No description provided for @settingsReplayPrefillPlanned.
  ///
  /// In en, this message translates to:
  /// **'Planned values'**
  String get settingsReplayPrefillPlanned;

  /// No description provided for @workoutSummaryDoAgain.
  ///
  /// In en, this message translates to:
  /// **'Do again'**
  String get workoutSummaryDoAgain;

  /// No description provided for @workoutActionReplay.
  ///
  /// In en, this message translates to:
  /// **'Replay'**
  String get workoutActionReplay;

  /// No description provided for @workoutActionDuplicate.
  ///
  /// In en, this message translates to:
  /// **'Duplicate'**
  String get workoutActionDuplicate;

  /// No description provided for @workoutDetailPlannedSetReps.
  ///
  /// In en, this message translates to:
  /// **'{reps} × {weight} {unit}'**
  String workoutDetailPlannedSetReps(String reps, String weight, String unit);

  /// No description provided for @workoutDetailPlannedSetDuration.
  ///
  /// In en, this message translates to:
  /// **'{minutes} min'**
  String workoutDetailPlannedSetDuration(String minutes);

  /// No description provided for @workoutDetailPlannedSetEmpty.
  ///
  /// In en, this message translates to:
  /// **'—'**
  String get workoutDetailPlannedSetEmpty;

  /// No description provided for @workoutDetailPlannedSetRest.
  ///
  /// In en, this message translates to:
  /// **'{planned} · rest {rest}'**
  String workoutDetailPlannedSetRest(Object planned, Object rest);

  /// No description provided for @workoutDetailActualSetReps.
  ///
  /// In en, this message translates to:
  /// **'{reps} × {weight} {unit}'**
  String workoutDetailActualSetReps(String reps, String weight, String unit);

  /// No description provided for @workoutDetailActualSetWeight.
  ///
  /// In en, this message translates to:
  /// **'{weight} {unit}'**
  String workoutDetailActualSetWeight(String weight, String unit);

  /// No description provided for @workoutDetailActualSetDuration.
  ///
  /// In en, this message translates to:
  /// **'{reps} min'**
  String workoutDetailActualSetDuration(String reps);

  /// No description provided for @workoutDetailActualSetDistance.
  ///
  /// In en, this message translates to:
  /// **'{distance} m'**
  String workoutDetailActualSetDistance(String distance);

  /// No description provided for @workoutDetailActualSetTime.
  ///
  /// In en, this message translates to:
  /// **'{value} · {time}'**
  String workoutDetailActualSetTime(String value, String time);

  /// No description provided for @workoutDetailActualSetEmpty.
  ///
  /// In en, this message translates to:
  /// **'—'**
  String get workoutDetailActualSetEmpty;

  /// No description provided for @bodyMetricsTitle.
  ///
  /// In en, this message translates to:
  /// **'Body Metrics'**
  String get bodyMetricsTitle;

  /// No description provided for @bodyMetricsAddWeight.
  ///
  /// In en, this message translates to:
  /// **'Add weight'**
  String get bodyMetricsAddWeight;

  /// No description provided for @bodyMetricsAddHeight.
  ///
  /// In en, this message translates to:
  /// **'Add height'**
  String get bodyMetricsAddHeight;

  /// No description provided for @bodyMetricsWeightLabel.
  ///
  /// In en, this message translates to:
  /// **'Weight (kg)'**
  String get bodyMetricsWeightLabel;

  /// No description provided for @bodyMetricsHeightLabel.
  ///
  /// In en, this message translates to:
  /// **'Height (cm)'**
  String get bodyMetricsHeightLabel;

  /// No description provided for @bodyMetricsDialogWeightTitle.
  ///
  /// In en, this message translates to:
  /// **'New weight entry'**
  String get bodyMetricsDialogWeightTitle;

  /// No description provided for @bodyMetricsDialogHeightTitle.
  ///
  /// In en, this message translates to:
  /// **'New height entry'**
  String get bodyMetricsDialogHeightTitle;

  /// No description provided for @bodyMetricsValueRequired.
  ///
  /// In en, this message translates to:
  /// **'Enter a value'**
  String get bodyMetricsValueRequired;

  /// No description provided for @bodyMetricsValuePositive.
  ///
  /// In en, this message translates to:
  /// **'Value must be greater than 0'**
  String get bodyMetricsValuePositive;

  /// No description provided for @bodyMetricsEmptyWeight.
  ///
  /// In en, this message translates to:
  /// **'No weight entries yet.'**
  String get bodyMetricsEmptyWeight;

  /// No description provided for @bodyMetricsEmptyHeight.
  ///
  /// In en, this message translates to:
  /// **'No height entries yet.'**
  String get bodyMetricsEmptyHeight;

  /// No description provided for @bodyMetricsLatestWeight.
  ///
  /// In en, this message translates to:
  /// **'Latest: {value} {unit}'**
  String bodyMetricsLatestWeight(String value, String unit);

  /// No description provided for @bodyMetricsLatestHeight.
  ///
  /// In en, this message translates to:
  /// **'Latest: {value} {unit}'**
  String bodyMetricsLatestHeight(String value, String unit);

  /// No description provided for @bodyMetricsValueKg.
  ///
  /// In en, this message translates to:
  /// **'{value} {unit}'**
  String bodyMetricsValueKg(String value, String unit);

  /// No description provided for @bodyMetricsValueCm.
  ///
  /// In en, this message translates to:
  /// **'{value} cm'**
  String bodyMetricsValueCm(String value);

  /// No description provided for @bodyMetricsGoal.
  ///
  /// In en, this message translates to:
  /// **'Goal: {goal}'**
  String bodyMetricsGoal(String goal);

  /// No description provided for @restTimerTitle.
  ///
  /// In en, this message translates to:
  /// **'Rest timer'**
  String get restTimerTitle;

  /// No description provided for @restTimerCancel.
  ///
  /// In en, this message translates to:
  /// **'Cancel rest'**
  String get restTimerCancel;

  /// No description provided for @restTimerMinutes.
  ///
  /// In en, this message translates to:
  /// **'{minutes} min'**
  String restTimerMinutes(int minutes);

  /// No description provided for @activeWorkoutElapsedLabel.
  ///
  /// In en, this message translates to:
  /// **'Elapsed'**
  String get activeWorkoutElapsedLabel;

  /// No description provided for @activeWorkoutRestLabel.
  ///
  /// In en, this message translates to:
  /// **'Rest'**
  String get activeWorkoutRestLabel;

  /// No description provided for @activeWorkoutResume.
  ///
  /// In en, this message translates to:
  /// **'Resume'**
  String get activeWorkoutResume;

  /// No description provided for @restAlarmTitle.
  ///
  /// In en, this message translates to:
  /// **'Rest is over'**
  String get restAlarmTitle;

  /// No description provided for @restAlarmBody.
  ///
  /// In en, this message translates to:
  /// **'Your planned rest is complete.'**
  String get restAlarmBody;

  /// No description provided for @restAlarmBodyWithDuration.
  ///
  /// In en, this message translates to:
  /// **'Your planned rest of {duration} is complete.'**
  String restAlarmBodyWithDuration(String duration);

  /// No description provided for @workoutSummaryAppBar.
  ///
  /// In en, this message translates to:
  /// **'Summary'**
  String get workoutSummaryAppBar;

  /// No description provided for @workoutSummaryEdit.
  ///
  /// In en, this message translates to:
  /// **'Edit workout'**
  String get workoutSummaryEdit;

  /// No description provided for @workoutSummarySetLabel.
  ///
  /// In en, this message translates to:
  /// **'Set {number}'**
  String workoutSummarySetLabel(int number);

  /// No description provided for @workoutSummarySetRest.
  ///
  /// In en, this message translates to:
  /// **'rest {rest}'**
  String workoutSummarySetRest(String rest);

  /// No description provided for @workoutSummaryDone.
  ///
  /// In en, this message translates to:
  /// **'Done'**
  String get workoutSummaryDone;

  /// No description provided for @workoutSummaryDurationLabel.
  ///
  /// In en, this message translates to:
  /// **'Duration'**
  String get workoutSummaryDurationLabel;

  /// No description provided for @workoutSummaryEnergyLabel.
  ///
  /// In en, this message translates to:
  /// **'Estimated energy'**
  String get workoutSummaryEnergyLabel;

  /// No description provided for @workoutSummaryEnergyValue.
  ///
  /// In en, this message translates to:
  /// **'~{kcal} kcal'**
  String workoutSummaryEnergyValue(int kcal);

  /// No description provided for @workoutSummaryEnergyNotCounted.
  ///
  /// In en, this message translates to:
  /// **'Not counted: {names}'**
  String workoutSummaryEnergyNotCounted(String names);

  /// No description provided for @workoutSummaryAvgRest.
  ///
  /// In en, this message translates to:
  /// **'Average rest'**
  String get workoutSummaryAvgRest;

  /// No description provided for @workoutSummaryVolume.
  ///
  /// In en, this message translates to:
  /// **'Volume'**
  String get workoutSummaryVolume;

  /// No description provided for @workoutSummaryMaxWeight.
  ///
  /// In en, this message translates to:
  /// **'Max weight'**
  String get workoutSummaryMaxWeight;

  /// No description provided for @workoutSummaryTotalReps.
  ///
  /// In en, this message translates to:
  /// **'Total reps'**
  String get workoutSummaryTotalReps;

  /// No description provided for @workoutSummaryTotalDuration.
  ///
  /// In en, this message translates to:
  /// **'Total duration'**
  String get workoutSummaryTotalDuration;

  /// No description provided for @workoutSummaryTotalDistance.
  ///
  /// In en, this message translates to:
  /// **'Total distance'**
  String get workoutSummaryTotalDistance;

  /// No description provided for @workoutSummaryValueKg.
  ///
  /// In en, this message translates to:
  /// **'{value} {unit}'**
  String workoutSummaryValueKg(String value, String unit);

  /// No description provided for @workoutSummaryDistanceValue.
  ///
  /// In en, this message translates to:
  /// **'{distance} m'**
  String workoutSummaryDistanceValue(String distance);

  /// settingsRateRow
  ///
  /// In en, this message translates to:
  /// **'{base} → {target}: {rate}'**
  String settingsRateRow(String target, num rate, String base);

  /// settingsRateInverse
  ///
  /// In en, this message translates to:
  /// **'1 {base} = {rate} {code}'**
  String settingsRateInverse(String base, String rate, String code);

  /// settingsRateUpdated
  ///
  /// In en, this message translates to:
  /// **'Updated {date}'**
  String settingsRateUpdated(String date);

  /// transactionRateUsed
  ///
  /// In en, this message translates to:
  /// **'converted at {rate} {base} per {code}'**
  String transactionRateUsed(String rate, String base, String code);

  /// accountDeleteBlockedBody
  ///
  /// In en, this message translates to:
  /// **'This account is used by {count} transaction(s) and cannot be deleted.'**
  String accountDeleteBlockedBody(int count);

  /// accountDeleteBlockedTitle
  ///
  /// In en, this message translates to:
  /// **'Account in use'**
  String get accountDeleteBlockedTitle;

  /// accountDeleteConfirmBody
  ///
  /// In en, this message translates to:
  /// **'Deleting account \'{name}\' will also delete its transactions and receipts.'**
  String accountDeleteConfirmBody(String name);

  /// accountDeleteConfirmTitle
  ///
  /// In en, this message translates to:
  /// **'Delete account?'**
  String get accountDeleteConfirmTitle;

  /// accountFormEditTitle
  ///
  /// In en, this message translates to:
  /// **'Edit account'**
  String get accountFormEditTitle;

  /// accountFormNameLabel
  ///
  /// In en, this message translates to:
  /// **'Name'**
  String get accountFormNameLabel;

  /// accountFormNameRequired
  ///
  /// In en, this message translates to:
  /// **'Enter a name'**
  String get accountFormNameRequired;

  /// accountFormNewTitle
  ///
  /// In en, this message translates to:
  /// **'New account'**
  String get accountFormNewTitle;

  /// accountFormOpeningHelper
  ///
  /// In en, this message translates to:
  /// **'How much was already in this account when you started tracking it. Leave 0 if you are not sure.'**
  String get accountFormOpeningHelper;

  /// accountFormIntro
  ///
  /// In en, this message translates to:
  /// **'Track a wallet, bank account, or card.'**
  String get accountFormIntro;

  /// accountFormNoteLabel
  ///
  /// In en, this message translates to:
  /// **'Account Form Note Label'**
  String get accountFormNoteLabel;

  /// accountFormOpeningLabel
  ///
  /// In en, this message translates to:
  /// **'Starting balance'**
  String get accountFormOpeningLabel;

  /// accountFormTypeLabel
  ///
  /// In en, this message translates to:
  /// **'Type'**
  String get accountFormTypeLabel;

  /// accountOpeningLabel
  ///
  /// In en, this message translates to:
  /// **'Starting balance: {value}'**
  String accountOpeningLabel(String value);

  /// accountReceipts
  ///
  /// In en, this message translates to:
  /// **'Receipts'**
  String get accountReceipts;

  /// accountTransactions
  ///
  /// In en, this message translates to:
  /// **'Transactions'**
  String get accountTransactions;

  /// accountTypeBank
  ///
  /// In en, this message translates to:
  /// **'Bank account'**
  String get accountTypeBank;

  /// accountTypeCash
  ///
  /// In en, this message translates to:
  /// **'Cash'**
  String get accountTypeCash;

  /// accountTypeCredit
  ///
  /// In en, this message translates to:
  /// **'Credit card'**
  String get accountTypeCredit;

  /// accountTypeInvestment
  ///
  /// In en, this message translates to:
  /// **'Investment'**
  String get accountTypeInvestment;

  /// accountTypeOther
  ///
  /// In en, this message translates to:
  /// **'Other'**
  String get accountTypeOther;

  /// accountTypeSavings
  ///
  /// In en, this message translates to:
  /// **'Savings'**
  String get accountTypeSavings;

  /// accountTypeSecurities
  ///
  /// In en, this message translates to:
  /// **'Securities'**
  String get accountTypeSecurities;

  /// budgetAccounts
  ///
  /// In en, this message translates to:
  /// **'Accounts'**
  String get budgetAccounts;

  /// budgetAdd
  ///
  /// In en, this message translates to:
  /// **'Budget Add'**
  String get budgetAdd;

  /// budgetEmptyBody
  ///
  /// In en, this message translates to:
  /// **'Budget Empty Body'**
  String get budgetEmptyBody;

  /// budgetEmptyTitle
  ///
  /// In en, this message translates to:
  /// **'Budget Empty Title'**
  String get budgetEmptyTitle;

  /// budgetFabAccount
  ///
  /// In en, this message translates to:
  /// **'Budget Fab Account'**
  String get budgetFabAccount;

  /// budgetFabExpense
  ///
  /// In en, this message translates to:
  /// **'Budget Fab Expense'**
  String get budgetFabExpense;

  /// budgetFabIncome
  ///
  /// In en, this message translates to:
  /// **'Budget Fab Income'**
  String get budgetFabIncome;

  /// budgetFabTransfer
  ///
  /// In en, this message translates to:
  /// **'Budget Fab Transfer'**
  String get budgetFabTransfer;

  /// budgetMonthExpense
  ///
  /// In en, this message translates to:
  /// **'Expenses this month'**
  String get budgetMonthExpense;

  /// budgetMonthIncome
  ///
  /// In en, this message translates to:
  /// **'Income this month'**
  String get budgetMonthIncome;

  /// budgetNoReceipts
  ///
  /// In en, this message translates to:
  /// **'No receipts yet'**
  String get budgetNoReceipts;

  /// budgetNoTransactions
  ///
  /// In en, this message translates to:
  /// **'No transactions yet'**
  String get budgetNoTransactions;

  /// budgetPendingReceipts
  ///
  /// In en, this message translates to:
  /// **'{count} receipt(s) awaiting review'**
  String budgetPendingReceipts(int count);

  /// budgetRecentTransactions
  ///
  /// In en, this message translates to:
  /// **'Recent transactions'**
  String get budgetRecentTransactions;

  /// budgetThisMonth
  ///
  /// In en, this message translates to:
  /// **'Budget This Month'**
  String get budgetThisMonth;

  /// budgetViewAll
  ///
  /// In en, this message translates to:
  /// **'View all'**
  String get budgetViewAll;

  /// commonDelete
  ///
  /// In en, this message translates to:
  /// **'Delete'**
  String get commonDelete;

  /// receiptAppBar
  ///
  /// In en, this message translates to:
  /// **'Receipt'**
  String get receiptAppBar;

  /// receiptCreateDraft
  ///
  /// In en, this message translates to:
  /// **'Create draft'**
  String get receiptCreateDraft;

  /// receiptDeleteConfirmBody
  ///
  /// In en, this message translates to:
  /// **'Delete this receipt?'**
  String get receiptDeleteConfirmBody;

  /// receiptDeleteConfirmTitle
  ///
  /// In en, this message translates to:
  /// **'Delete receipt?'**
  String get receiptDeleteConfirmTitle;

  /// receiptEmptyBody
  ///
  /// In en, this message translates to:
  /// **'No receipts yet. Take a photo of a receipt to start tracking.'**
  String get receiptEmptyBody;

  /// receiptListAppBar
  ///
  /// In en, this message translates to:
  /// **'Receipts'**
  String get receiptListAppBar;

  /// receiptNotFound
  ///
  /// In en, this message translates to:
  /// **'Receipt not found'**
  String get receiptNotFound;

  /// receiptNotParsed
  ///
  /// In en, this message translates to:
  /// **'Not parsed yet'**
  String get receiptNotParsed;

  /// receiptParsed
  ///
  /// In en, this message translates to:
  /// **'Parsed'**
  String get receiptParsed;

  /// Shown while the server-side OCR job is running on a receipt
  ///
  /// In en, this message translates to:
  /// **'Parsing receipt…'**
  String get receiptParsing;

  /// receiptParsedData
  ///
  /// In en, this message translates to:
  /// **'Parsed data'**
  String get receiptParsedData;

  /// receiptPickGallery
  ///
  /// In en, this message translates to:
  /// **'From gallery'**
  String get receiptPickGallery;

  /// receiptReviewDraft
  ///
  /// In en, this message translates to:
  /// **'Review draft'**
  String get receiptReviewDraft;

  /// receiptStatusLabel
  ///
  /// In en, this message translates to:
  /// **'{status}'**
  String receiptStatusLabel(String status);

  /// receiptStatusShort
  ///
  /// In en, this message translates to:
  /// **'{status}'**
  String receiptStatusShort(String status);

  /// receiptTakePhoto
  ///
  /// In en, this message translates to:
  /// **'Take photo'**
  String get receiptTakePhoto;

  /// receiptUpload
  ///
  /// In en, this message translates to:
  /// **'Upload'**
  String get receiptUpload;

  /// settingsCurrencyBudget
  ///
  /// In en, this message translates to:
  /// **'Budget currency'**
  String get settingsCurrencyBudget;

  /// settingsFxRates
  ///
  /// In en, this message translates to:
  /// **'Exchange rates'**
  String get settingsFxRates;

  /// settingsFxRatesEmpty
  ///
  /// In en, this message translates to:
  /// **'No exchange rates configured'**
  String get settingsFxRatesEmpty;

  /// settingsFxRefresh
  ///
  /// In en, this message translates to:
  /// **'Refresh rates'**
  String get settingsFxRefresh;

  /// transactionAmountInvalid
  ///
  /// In en, this message translates to:
  /// **'Enter a valid amount'**
  String get transactionAmountInvalid;

  /// transactionCategoryLabel
  ///
  /// In en, this message translates to:
  /// **'Category'**
  String get transactionCategoryLabel;

  /// transactionConvertedLabel
  ///
  /// In en, this message translates to:
  /// **'≈ {amount} in base currency'**
  String transactionConvertedLabel(String amount);

  /// transactionDraft
  ///
  /// In en, this message translates to:
  /// **'Draft'**
  String get transactionDraft;

  /// transactionDraftHint
  ///
  /// In en, this message translates to:
  /// **'Draft from a scanned receipt — check the details before saving'**
  String get transactionDraftHint;

  /// transactionHasReceipt
  ///
  /// In en, this message translates to:
  /// **'Receipt attached'**
  String get transactionHasReceipt;

  /// transactionListAppBar
  ///
  /// In en, this message translates to:
  /// **'Transactions'**
  String get transactionListAppBar;

  /// transactionTypeExpense
  ///
  /// In en, this message translates to:
  /// **'Expense'**
  String get transactionTypeExpense;

  /// transactionTypeIncome
  ///
  /// In en, this message translates to:
  /// **'Income'**
  String get transactionTypeIncome;

  /// transactionTypeTransfer
  ///
  /// In en, this message translates to:
  /// **'Transfer'**
  String get transactionTypeTransfer;

  /// budgetAppBar
  ///
  /// In en, this message translates to:
  /// **'Budget'**
  String get budgetAppBar;

  /// budgetSubtitle
  ///
  /// In en, this message translates to:
  /// **'Accounts, transactions and receipts'**
  String get budgetSubtitle;

  /// budgetTotalBalance
  ///
  /// In en, this message translates to:
  /// **'Total balance'**
  String get budgetTotalBalance;

  /// budgetNetWorth
  ///
  /// In en, this message translates to:
  /// **'Net worth'**
  String get budgetNetWorth;

  /// budgetIncomeLabel
  ///
  /// In en, this message translates to:
  /// **'Income'**
  String get budgetIncomeLabel;

  /// budgetExpenseLabel
  ///
  /// In en, this message translates to:
  /// **'Expense'**
  String get budgetExpenseLabel;

  /// budgetEmptyAccounts
  ///
  /// In en, this message translates to:
  /// **'No accounts yet. They come from the server: pull Budget in Sync to fetch them.'**
  String get budgetEmptyAccounts;

  /// budgetAddAccount
  ///
  /// In en, this message translates to:
  /// **'Add account'**
  String get budgetAddAccount;

  /// budgetAddTransaction
  ///
  /// In en, this message translates to:
  /// **'Add transaction'**
  String get budgetAddTransaction;

  /// accountFormTitleNew
  ///
  /// In en, this message translates to:
  /// **'New account'**
  String get accountFormTitleNew;

  /// accountFormTitleEdit
  ///
  /// In en, this message translates to:
  /// **'Edit account'**
  String get accountFormTitleEdit;

  /// accountNameLabel
  ///
  /// In en, this message translates to:
  /// **'Name'**
  String get accountNameLabel;

  /// accountTypeLabel
  ///
  /// In en, this message translates to:
  /// **'Type'**
  String get accountTypeLabel;

  /// accountCurrencyLabel
  ///
  /// In en, this message translates to:
  /// **'Currency'**
  String get accountCurrencyLabel;

  /// accountInitialBalanceLabel
  ///
  /// In en, this message translates to:
  /// **'Initial balance'**
  String get accountInitialBalanceLabel;

  /// accountSave
  ///
  /// In en, this message translates to:
  /// **'Save'**
  String get accountSave;

  /// accountDetailTitle
  ///
  /// In en, this message translates to:
  /// **'Account'**
  String get accountDetailTitle;

  /// accountDelete
  ///
  /// In en, this message translates to:
  /// **'Delete account'**
  String get accountDelete;

  /// accountTransactionsTitle
  ///
  /// In en, this message translates to:
  /// **'Transactions'**
  String get accountTransactionsTitle;

  /// accountBalanceLabel
  ///
  /// In en, this message translates to:
  /// **'Balance'**
  String get accountBalanceLabel;

  /// accountEdit
  ///
  /// In en, this message translates to:
  /// **'Edit'**
  String get accountEdit;

  /// transactionFormNewExpenseTitle
  ///
  /// In en, this message translates to:
  /// **'New expense'**
  String get transactionFormNewExpenseTitle;

  /// transactionFormNewIncomeTitle
  ///
  /// In en, this message translates to:
  /// **'New income'**
  String get transactionFormNewIncomeTitle;

  /// transactionFormTransferTitle
  ///
  /// In en, this message translates to:
  /// **'Transfer'**
  String get transactionFormTransferTitle;

  /// transactionFormEditTitle
  ///
  /// In en, this message translates to:
  /// **'Edit transaction'**
  String get transactionFormEditTitle;

  /// transactionTypeLabel
  ///
  /// In en, this message translates to:
  /// **'Type'**
  String get transactionTypeLabel;

  /// transactionAmountLabel
  ///
  /// In en, this message translates to:
  /// **'Amount'**
  String get transactionAmountLabel;

  /// transactionCurrencyLabel
  ///
  /// In en, this message translates to:
  /// **'Currency'**
  String get transactionCurrencyLabel;

  /// transactionDateLabel
  ///
  /// In en, this message translates to:
  /// **'Date'**
  String get transactionDateLabel;

  /// transactionNoteLabel
  ///
  /// In en, this message translates to:
  /// **'Note'**
  String get transactionNoteLabel;

  /// transactionAccountLabel
  ///
  /// In en, this message translates to:
  /// **'Account'**
  String get transactionAccountLabel;

  /// transactionToAccountLabel
  ///
  /// In en, this message translates to:
  /// **'To account'**
  String get transactionToAccountLabel;

  /// transactionReceiptLabel
  ///
  /// In en, this message translates to:
  /// **'Receipt'**
  String get transactionReceiptLabel;

  /// transactionSave
  ///
  /// In en, this message translates to:
  /// **'Save'**
  String get transactionSave;

  /// transactionDelete
  ///
  /// In en, this message translates to:
  /// **'Delete'**
  String get transactionDelete;

  /// transactionDraftBadge
  ///
  /// In en, this message translates to:
  /// **'Draft'**
  String get transactionDraftBadge;

  /// transactionConfirmDraft
  ///
  /// In en, this message translates to:
  /// **'Confirm'**
  String get transactionConfirmDraft;

  /// transactionTransferSameAccount
  ///
  /// In en, this message translates to:
  /// **'Transfer needs two different accounts.'**
  String get transactionTransferSameAccount;

  /// transactionAccountRequired
  ///
  /// In en, this message translates to:
  /// **'An account is required.'**
  String get transactionAccountRequired;

  /// transactionTransferAccountsRequired
  ///
  /// In en, this message translates to:
  /// **'Both accounts are required for a transfer.'**
  String get transactionTransferAccountsRequired;

  /// transactionAmountPositive
  ///
  /// In en, this message translates to:
  /// **'Amount must be greater than zero.'**
  String get transactionAmountPositive;

  /// receiptListTitle
  ///
  /// In en, this message translates to:
  /// **'Receipts'**
  String get receiptListTitle;

  /// receiptCapture
  ///
  /// In en, this message translates to:
  /// **'Capture receipt'**
  String get receiptCapture;

  /// receiptCaptureStandalone
  ///
  /// In en, this message translates to:
  /// **'Standalone receipt'**
  String get receiptCaptureStandalone;

  /// receiptUploadError
  ///
  /// In en, this message translates to:
  /// **'Failed to upload receipt'**
  String get receiptUploadError;

  /// receiptViewTitle
  ///
  /// In en, this message translates to:
  /// **'Receipt'**
  String get receiptViewTitle;

  /// receiptStatusLocal
  ///
  /// In en, this message translates to:
  /// **'Local'**
  String get receiptStatusLocal;

  /// receiptStatusUploading
  ///
  /// In en, this message translates to:
  /// **'Uploading'**
  String get receiptStatusUploading;

  /// receiptStatusUploaded
  ///
  /// In en, this message translates to:
  /// **'Uploaded'**
  String get receiptStatusUploaded;

  /// receiptStatusError
  ///
  /// In en, this message translates to:
  /// **'Error'**
  String get receiptStatusError;

  /// receiptAttach
  ///
  /// In en, this message translates to:
  /// **'Attach to transaction'**
  String get receiptAttach;

  /// receiptChooseSource
  ///
  /// In en, this message translates to:
  /// **'Choose source'**
  String get receiptChooseSource;

  /// receiptFromCamera
  ///
  /// In en, this message translates to:
  /// **'Camera'**
  String get receiptFromCamera;

  /// receiptFromGallery
  ///
  /// In en, this message translates to:
  /// **'Gallery'**
  String get receiptFromGallery;

  /// commonRetry
  ///
  /// In en, this message translates to:
  /// **'Retry'**
  String get commonRetry;

  /// settingsBaseCurrency
  ///
  /// In en, this message translates to:
  /// **'Base currency'**
  String get settingsBaseCurrency;

  /// settingsCategoryFx
  ///
  /// In en, this message translates to:
  /// **'Exchange rates'**
  String get settingsCategoryFx;

  /// settingsRefreshRates
  ///
  /// In en, this message translates to:
  /// **'Refresh rates'**
  String get settingsRefreshRates;

  /// settingsEditRate
  ///
  /// In en, this message translates to:
  /// **'Edit rate'**
  String get settingsEditRate;

  /// settingsRateBase
  ///
  /// In en, this message translates to:
  /// **'Per 1 {base}'**
  String settingsRateBase(Object base);

  /// settingsRateInvalid
  ///
  /// In en, this message translates to:
  /// **'Enter a positive rate.'**
  String get settingsRateInvalid;

  /// tabBudget
  ///
  /// In en, this message translates to:
  /// **'Budget'**
  String get tabBudget;

  /// No description provided for @plannerViewDay.
  ///
  /// In en, this message translates to:
  /// **'Day view'**
  String get plannerViewDay;

  /// No description provided for @plannerViewWeek.
  ///
  /// In en, this message translates to:
  /// **'Week view'**
  String get plannerViewWeek;

  /// No description provided for @plannerViewMonth.
  ///
  /// In en, this message translates to:
  /// **'Month view'**
  String get plannerViewMonth;

  /// No description provided for @plannerGoToday.
  ///
  /// In en, this message translates to:
  /// **'Go to today'**
  String get plannerGoToday;

  /// No description provided for @goalLinkTask.
  ///
  /// In en, this message translates to:
  /// **'Link task'**
  String get goalLinkTask;

  /// No description provided for @goalUnlinkTask.
  ///
  /// In en, this message translates to:
  /// **'Unlink task'**
  String get goalUnlinkTask;

  /// No description provided for @goalSearchTasksHint.
  ///
  /// In en, this message translates to:
  /// **'Search tasks…'**
  String get goalSearchTasksHint;

  /// No description provided for @linkGoal.
  ///
  /// In en, this message translates to:
  /// **'Link goal'**
  String get linkGoal;

  /// No description provided for @unlinkGoal.
  ///
  /// In en, this message translates to:
  /// **'Unlink goal'**
  String get unlinkGoal;

  /// No description provided for @linkNote.
  ///
  /// In en, this message translates to:
  /// **'Link note'**
  String get linkNote;

  /// No description provided for @unlinkNote.
  ///
  /// In en, this message translates to:
  /// **'Unlink note'**
  String get unlinkNote;

  /// No description provided for @plannerViewGoals.
  ///
  /// In en, this message translates to:
  /// **'Goals view'**
  String get plannerViewGoals;

  /// No description provided for @plannerModeTimeline.
  ///
  /// In en, this message translates to:
  /// **'Timeline'**
  String get plannerModeTimeline;

  /// No description provided for @plannerModeInitiatives.
  ///
  /// In en, this message translates to:
  /// **'Initiatives'**
  String get plannerModeInitiatives;

  /// No description provided for @prioritiesTitle.
  ///
  /// In en, this message translates to:
  /// **'Tags'**
  String get prioritiesTitle;

  /// No description provided for @prioritiesManage.
  ///
  /// In en, this message translates to:
  /// **'Manage tags'**
  String get prioritiesManage;

  /// No description provided for @prioritiesAdd.
  ///
  /// In en, this message translates to:
  /// **'Add tag'**
  String get prioritiesAdd;

  /// No description provided for @prioritiesRename.
  ///
  /// In en, this message translates to:
  /// **'Rename tag'**
  String get prioritiesRename;

  /// No description provided for @prioritiesNameLabel.
  ///
  /// In en, this message translates to:
  /// **'Name'**
  String get prioritiesNameLabel;

  /// No description provided for @prioritiesNameRequired.
  ///
  /// In en, this message translates to:
  /// **'Enter a name'**
  String get prioritiesNameRequired;

  /// No description provided for @prioritiesAlreadyExists.
  ///
  /// In en, this message translates to:
  /// **'A tag with this name already exists.'**
  String get prioritiesAlreadyExists;

  /// No description provided for @prioritiesColor.
  ///
  /// In en, this message translates to:
  /// **'Color'**
  String get prioritiesColor;

  /// No description provided for @prioritiesDeleteConfirmTitle.
  ///
  /// In en, this message translates to:
  /// **'Delete tag?'**
  String get prioritiesDeleteConfirmTitle;

  /// No description provided for @prioritiesDeleteConfirmBody.
  ///
  /// In en, this message translates to:
  /// **'“{name}” will be removed from {count, plural, =0{no items} other{{count} items}}.'**
  String prioritiesDeleteConfirmBody(num count, Object name);

  /// No description provided for @prioritiesEmpty.
  ///
  /// In en, this message translates to:
  /// **'No tags yet. Create one to start organizing your goals, tasks and notes.'**
  String get prioritiesEmpty;

  /// No description provided for @prioritiesUsageCount.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =0{unused} =1{1 item} other{{count} items}}'**
  String prioritiesUsageCount(num count);

  /// No description provided for @tagsFilterAll.
  ///
  /// In en, this message translates to:
  /// **'All'**
  String get tagsFilterAll;

  /// No description provided for @initiativesEmptyAllTitle.
  ///
  /// In en, this message translates to:
  /// **'No goals yet'**
  String get initiativesEmptyAllTitle;

  /// No description provided for @initiativesEmptyAll.
  ///
  /// In en, this message translates to:
  /// **'Create a goal to aim at an outcome.'**
  String get initiativesEmptyAll;

  /// No description provided for @initiativesEmptyFilterTitle.
  ///
  /// In en, this message translates to:
  /// **'No matching initiatives'**
  String get initiativesEmptyFilterTitle;

  /// No description provided for @initiativesEmptyFilter.
  ///
  /// In en, this message translates to:
  /// **'No goals carry the selected tags.'**
  String get initiativesEmptyFilter;

  /// No description provided for @goalsNew.
  ///
  /// In en, this message translates to:
  /// **'New goal'**
  String get goalsNew;

  /// No description provided for @goalsEdit.
  ///
  /// In en, this message translates to:
  /// **'Edit goal'**
  String get goalsEdit;

  /// No description provided for @goalsMissing.
  ///
  /// In en, this message translates to:
  /// **'Goal not found.'**
  String get goalsMissing;

  /// No description provided for @goalsFormTitleLabel.
  ///
  /// In en, this message translates to:
  /// **'Goal'**
  String get goalsFormTitleLabel;

  /// No description provided for @goalsFormTitleHint.
  ///
  /// In en, this message translates to:
  /// **'e.g. Run a 10k race'**
  String get goalsFormTitleHint;

  /// No description provided for @goalsFormTitleRequired.
  ///
  /// In en, this message translates to:
  /// **'Enter a goal'**
  String get goalsFormTitleRequired;

  /// No description provided for @goalsFormDescriptionLabel.
  ///
  /// In en, this message translates to:
  /// **'Description'**
  String get goalsFormDescriptionLabel;

  /// No description provided for @goalsFormStartLabel.
  ///
  /// In en, this message translates to:
  /// **'Start date'**
  String get goalsFormStartLabel;

  /// No description provided for @goalsFormEndLabel.
  ///
  /// In en, this message translates to:
  /// **'Target date (optional)'**
  String get goalsFormEndLabel;

  /// No description provided for @goalsNoEndDate.
  ///
  /// In en, this message translates to:
  /// **'Open-ended'**
  String get goalsNoEndDate;

  /// No description provided for @goalsFormStatusLabel.
  ///
  /// In en, this message translates to:
  /// **'Status'**
  String get goalsFormStatusLabel;

  /// No description provided for @goalsStatusPlanned.
  ///
  /// In en, this message translates to:
  /// **'Planned'**
  String get goalsStatusPlanned;

  /// No description provided for @goalsStatusActive.
  ///
  /// In en, this message translates to:
  /// **'Active'**
  String get goalsStatusActive;

  /// No description provided for @goalsStatusDone.
  ///
  /// In en, this message translates to:
  /// **'Done'**
  String get goalsStatusDone;

  /// No description provided for @goalsStatusAborted.
  ///
  /// In en, this message translates to:
  /// **'Aborted'**
  String get goalsStatusAborted;

  /// No description provided for @goalsTargetTypeLabel.
  ///
  /// In en, this message translates to:
  /// **'Target'**
  String get goalsTargetTypeLabel;

  /// No description provided for @goalsTargetTypeNone.
  ///
  /// In en, this message translates to:
  /// **'None'**
  String get goalsTargetTypeNone;

  /// No description provided for @goalsTargetTypeNumeric.
  ///
  /// In en, this message translates to:
  /// **'Numeric'**
  String get goalsTargetTypeNumeric;

  /// No description provided for @goalsTargetTypeBoolean.
  ///
  /// In en, this message translates to:
  /// **'Achieve'**
  String get goalsTargetTypeBoolean;

  /// No description provided for @goalsTargetValueLabel.
  ///
  /// In en, this message translates to:
  /// **'Target value'**
  String get goalsTargetValueLabel;

  /// No description provided for @goalsTargetValueInvalid.
  ///
  /// In en, this message translates to:
  /// **'Enter a number'**
  String get goalsTargetValueInvalid;

  /// No description provided for @goalsUnitLabel.
  ///
  /// In en, this message translates to:
  /// **'Unit'**
  String get goalsUnitLabel;

  /// No description provided for @goalsBaselineLabel.
  ///
  /// In en, this message translates to:
  /// **'Starting value'**
  String get goalsBaselineLabel;

  /// No description provided for @goalsReminderLabel.
  ///
  /// In en, this message translates to:
  /// **'Daily goal reminder'**
  String get goalsReminderLabel;

  /// No description provided for @goalsReminderSubtitle.
  ///
  /// In en, this message translates to:
  /// **'A notification keeps this goal on your radar.'**
  String get goalsReminderSubtitle;

  /// No description provided for @goalsReminderTimeLabel.
  ///
  /// In en, this message translates to:
  /// **'Reminder time'**
  String get goalsReminderTimeLabel;

  /// No description provided for @goalsRelatedTasks.
  ///
  /// In en, this message translates to:
  /// **'Related tasks'**
  String get goalsRelatedTasks;

  /// No description provided for @goalsNoLinkedTasks.
  ///
  /// In en, this message translates to:
  /// **'No related tasks yet.'**
  String get goalsNoLinkedTasks;

  /// No description provided for @goalsDeleteConfirmTitle.
  ///
  /// In en, this message translates to:
  /// **'Delete goal?'**
  String get goalsDeleteConfirmTitle;

  /// No description provided for @goalsDeleteConfirmBody.
  ///
  /// In en, this message translates to:
  /// **'The goal and its progress log will be permanently deleted.'**
  String get goalsDeleteConfirmBody;

  /// No description provided for @goalsMarkActive.
  ///
  /// In en, this message translates to:
  /// **'Activate'**
  String get goalsMarkActive;

  /// No description provided for @goalsMarkDone.
  ///
  /// In en, this message translates to:
  /// **'Mark done'**
  String get goalsMarkDone;

  /// No description provided for @goalsAbort.
  ///
  /// In en, this message translates to:
  /// **'Abort'**
  String get goalsAbort;

  /// No description provided for @goalsReopen.
  ///
  /// In en, this message translates to:
  /// **'Reopen'**
  String get goalsReopen;

  /// No description provided for @goalsProgressSection.
  ///
  /// In en, this message translates to:
  /// **'Progress'**
  String get goalsProgressSection;

  /// No description provided for @goalsRecordProgress.
  ///
  /// In en, this message translates to:
  /// **'Record progress'**
  String get goalsRecordProgress;

  /// No description provided for @goalsCurrentValueLabel.
  ///
  /// In en, this message translates to:
  /// **'Current'**
  String get goalsCurrentValueLabel;

  /// No description provided for @goalsTargetLabel.
  ///
  /// In en, this message translates to:
  /// **'Target'**
  String get goalsTargetLabel;

  /// No description provided for @goalsAchievedQuestion.
  ///
  /// In en, this message translates to:
  /// **'Achieved? (1 = yes)'**
  String get goalsAchievedQuestion;

  /// No description provided for @goalsAchieved.
  ///
  /// In en, this message translates to:
  /// **'Achieved'**
  String get goalsAchieved;

  /// No description provided for @goalsNotAchieved.
  ///
  /// In en, this message translates to:
  /// **'Not yet'**
  String get goalsNotAchieved;

  /// No description provided for @goalsProgressNoteHint.
  ///
  /// In en, this message translates to:
  /// **'Note (optional)'**
  String get goalsProgressNoteHint;

  /// No description provided for @goalsProgressDateLabel.
  ///
  /// In en, this message translates to:
  /// **'Recorded on'**
  String get goalsProgressDateLabel;

  /// No description provided for @goalsLogTitle.
  ///
  /// In en, this message translates to:
  /// **'Log'**
  String get goalsLogTitle;

  /// No description provided for @goalsNoProgressYet.
  ///
  /// In en, this message translates to:
  /// **'Nothing recorded yet.'**
  String get goalsNoProgressYet;

  /// No description provided for @goalsEmptyAllTitle.
  ///
  /// In en, this message translates to:
  /// **'No goals yet'**
  String get goalsEmptyAllTitle;

  /// No description provided for @goalsEmptyAll.
  ///
  /// In en, this message translates to:
  /// **'Set a long-term outcome to work toward and link it to your tags.'**
  String get goalsEmptyAll;

  /// No description provided for @goalsEmptyFilterTitle.
  ///
  /// In en, this message translates to:
  /// **'No goals here'**
  String get goalsEmptyFilterTitle;

  /// No description provided for @goalsEmptyFilter.
  ///
  /// In en, this message translates to:
  /// **'No goals carry the selected tags.'**
  String get goalsEmptyFilter;

  /// No description provided for @cascadeDeleteBody.
  ///
  /// In en, this message translates to:
  /// **'This will be permanently deleted.'**
  String get cascadeDeleteBody;

  /// No description provided for @cascadeDeleteBodyWithTasks.
  ///
  /// In en, this message translates to:
  /// **'Also delete {count} linked task(s)? You can keep them or delete them together.'**
  String cascadeDeleteBodyWithTasks(int count);

  /// No description provided for @cascadeDeleteOnly.
  ///
  /// In en, this message translates to:
  /// **'Delete only'**
  String get cascadeDeleteOnly;

  /// No description provided for @cascadeDeleteWithTasks.
  ///
  /// In en, this message translates to:
  /// **'Delete with tasks'**
  String get cascadeDeleteWithTasks;

  /// No description provided for @settingsCascadeDeleteLabel.
  ///
  /// In en, this message translates to:
  /// **'Delete behavior'**
  String get settingsCascadeDeleteLabel;

  /// No description provided for @settingsCascadeDeleteHelp.
  ///
  /// In en, this message translates to:
  /// **'When deleting a goal, choose whether to also delete its linked tasks.'**
  String get settingsCascadeDeleteHelp;

  /// No description provided for @settingsCascadeAsk.
  ///
  /// In en, this message translates to:
  /// **'Ask each time'**
  String get settingsCascadeAsk;

  /// No description provided for @settingsCascadeAlways.
  ///
  /// In en, this message translates to:
  /// **'Always delete tasks'**
  String get settingsCascadeAlways;

  /// No description provided for @settingsCascadeNever.
  ///
  /// In en, this message translates to:
  /// **'Never delete tasks'**
  String get settingsCascadeNever;

  /// No description provided for @templatesDuplicate.
  ///
  /// In en, this message translates to:
  /// **'Duplicate'**
  String get templatesDuplicate;

  /// No description provided for @cascadeDeleteTitleWithTasks.
  ///
  /// In en, this message translates to:
  /// **'Delete linked tasks?'**
  String get cascadeDeleteTitleWithTasks;

  /// No description provided for @cascadeDeleteKeepTasks.
  ///
  /// In en, this message translates to:
  /// **'Keep tasks'**
  String get cascadeDeleteKeepTasks;

  /// No description provided for @goalDeleted.
  ///
  /// In en, this message translates to:
  /// **'Goal \"{name}\" deleted'**
  String goalDeleted(String name);

  /// receiptsNonePending
  ///
  /// In en, this message translates to:
  /// **'Nothing waiting to be sent'**
  String get receiptsNonePending;

  /// receiptListSentNote
  ///
  /// In en, this message translates to:
  /// **'Sent receipts are removed from the phone and live on the server.'**
  String get receiptListSentNote;

  /// receiptSendAll
  ///
  /// In en, this message translates to:
  /// **'Send all'**
  String get receiptSendAll;

  /// receiptSendSelected
  ///
  /// In en, this message translates to:
  /// **'Send selected'**
  String get receiptSendSelected;

  /// receiptSelectedCount
  ///
  /// In en, this message translates to:
  /// **'{count} selected'**
  String receiptSelectedCount(int count);

  /// receiptSendingProgress
  ///
  /// In en, this message translates to:
  /// **'Sending {done} of {total}'**
  String receiptSendingProgress(int done, int total);

  /// Banner after a clean send; the receipts leave the phone
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =1{Receipt sent to the server} other{{count} receipts sent to the server}}'**
  String receiptSentToServer(int count);

  /// receiptSentCount
  ///
  /// In en, this message translates to:
  /// **'{count} sent'**
  String receiptSentCount(int count);

  /// receiptFailedCount
  ///
  /// In en, this message translates to:
  /// **'{count} failed'**
  String receiptFailedCount(int count);

  /// receiptNoPictureCount
  ///
  /// In en, this message translates to:
  /// **'{count} without a picture'**
  String receiptNoPictureCount(int count);

  /// receiptSaveFailedCount
  ///
  /// In en, this message translates to:
  /// **'{count} could not be added'**
  String receiptSaveFailedCount(int count);

  /// receiptsNoServer
  ///
  /// In en, this message translates to:
  /// **'No sync server configured — receipts stay on this phone.'**
  String get receiptsNoServer;

  /// receiptOpenSync
  ///
  /// In en, this message translates to:
  /// **'Open sync settings'**
  String get receiptOpenSync;

  /// receiptStatusParsing
  ///
  /// In en, this message translates to:
  /// **'Reading…'**
  String get receiptStatusParsing;

  /// No description provided for @syncHubTitle.
  ///
  /// In en, this message translates to:
  /// **'Sync & Backup'**
  String get syncHubTitle;

  /// No description provided for @syncGlobalPool.
  ///
  /// In en, this message translates to:
  /// **'Global pool'**
  String get syncGlobalPool;

  /// No description provided for @syncGlobalPoolHint.
  ///
  /// In en, this message translates to:
  /// **'Pull shared exercises, ingredients and currencies'**
  String get syncGlobalPoolHint;

  /// No description provided for @syncPersonalPool.
  ///
  /// In en, this message translates to:
  /// **'Personal pool'**
  String get syncPersonalPool;

  /// No description provided for @syncPersonalPoolHint.
  ///
  /// In en, this message translates to:
  /// **'Push/pull your tasks, notes, goals, workouts, templates, meals, body, budget'**
  String get syncPersonalPoolHint;

  /// No description provided for @syncLocalBackup.
  ///
  /// In en, this message translates to:
  /// **'Local backup'**
  String get syncLocalBackup;

  /// No description provided for @syncLocalBackupHint.
  ///
  /// In en, this message translates to:
  /// **'Export to file or restore from file'**
  String get syncLocalBackupHint;

  /// No description provided for @syncErrorUnreachable.
  ///
  /// In en, this message translates to:
  /// **'Cannot reach the server at {url}. Check that the sync server is running on the computer and that the phone is on the same Wi-Fi network (or configured via adb reverse). Use \"Test /health\" above to retry.'**
  String syncErrorUnreachable(String url);

  /// No description provided for @syncErrorServerTooOld.
  ///
  /// In en, this message translates to:
  /// **'This server is an older version that cannot receive this data yet. Update the sync server on the computer, then push again.'**
  String get syncErrorServerTooOld;

  /// No description provided for @syncErrorUnknownOperation.
  ///
  /// In en, this message translates to:
  /// **'The server does not recognise this sync operation — its version may be too old. Update the sync server on the computer, then try again.'**
  String get syncErrorUnknownOperation;

  /// No description provided for @syncErrorKeyRejected.
  ///
  /// In en, this message translates to:
  /// **'The server rejected the API key. Check the key for this server (remove it, then re-add or re-scan the QR code).'**
  String get syncErrorKeyRejected;

  /// No description provided for @syncErrorTooLarge.
  ///
  /// In en, this message translates to:
  /// **'This data set is too large for the server to accept in one go. Push fewer categories at once (uncheck some boxes above).'**
  String get syncErrorTooLarge;

  /// No description provided for @syncErrorServerInternal.
  ///
  /// In en, this message translates to:
  /// **'The server hit an internal problem while receiving this data. Its recent activity was logged on the computer — check the server console output.'**
  String get syncErrorServerInternal;

  /// No description provided for @syncConnected.
  ///
  /// In en, this message translates to:
  /// **'✓ Connected ({url})'**
  String syncConnected(String url);

  /// No description provided for @syncConnectionFailed.
  ///
  /// In en, this message translates to:
  /// **'Connection failed — {reason}'**
  String syncConnectionFailed(String reason);

  /// No description provided for @syncAddServer.
  ///
  /// In en, this message translates to:
  /// **'Add server'**
  String get syncAddServer;

  /// No description provided for @syncServerUrl.
  ///
  /// In en, this message translates to:
  /// **'Server URL'**
  String get syncServerUrl;

  /// No description provided for @syncApiKey.
  ///
  /// In en, this message translates to:
  /// **'API key'**
  String get syncApiKey;

  /// No description provided for @commonAdd.
  ///
  /// In en, this message translates to:
  /// **'Add'**
  String get commonAdd;

  /// No description provided for @syncInvalidUrl.
  ///
  /// In en, this message translates to:
  /// **'Invalid URL'**
  String get syncInvalidUrl;

  /// No description provided for @syncApiKeyRequired.
  ///
  /// In en, this message translates to:
  /// **'API key required'**
  String get syncApiKeyRequired;

  /// No description provided for @syncServerExists.
  ///
  /// In en, this message translates to:
  /// **'Server already exists'**
  String get syncServerExists;

  /// No description provided for @syncServers.
  ///
  /// In en, this message translates to:
  /// **'Servers'**
  String get syncServers;

  /// No description provided for @syncServersHint.
  ///
  /// In en, this message translates to:
  /// **'Add multiple server URL + API key pairs. Select active to sync. Keep adb reverse + http://127.0.0.1:3030 for hotspot.'**
  String get syncServersHint;

  /// No description provided for @syncNoServers.
  ///
  /// In en, this message translates to:
  /// **'No servers yet — add one via Scan QR or Add'**
  String get syncNoServers;

  /// No description provided for @syncRemoveServerTitle.
  ///
  /// In en, this message translates to:
  /// **'Remove server?'**
  String get syncRemoveServerTitle;

  /// No description provided for @syncRemoveServerBody.
  ///
  /// In en, this message translates to:
  /// **'Remove {label}?'**
  String syncRemoveServerBody(String label);

  /// No description provided for @syncScanQr.
  ///
  /// In en, this message translates to:
  /// **'Scan QR'**
  String get syncScanQr;

  /// No description provided for @syncNoActiveServer.
  ///
  /// In en, this message translates to:
  /// **'No active server'**
  String get syncNoActiveServer;

  /// No description provided for @syncTestHealth.
  ///
  /// In en, this message translates to:
  /// **'Test /health'**
  String get syncTestHealth;

  /// No description provided for @syncNever.
  ///
  /// In en, this message translates to:
  /// **'never'**
  String get syncNever;

  /// No description provided for @syncMinutesAgo.
  ///
  /// In en, this message translates to:
  /// **'{n}m ago'**
  String syncMinutesAgo(int n);

  /// No description provided for @syncHoursAgo.
  ///
  /// In en, this message translates to:
  /// **'{n}h ago'**
  String syncHoursAgo(int n);

  /// No description provided for @syncDaysAgo.
  ///
  /// In en, this message translates to:
  /// **'{n}d ago'**
  String syncDaysAgo(int n);

  /// No description provided for @syncLastSync.
  ///
  /// In en, this message translates to:
  /// **'Last sync: {when}'**
  String syncLastSync(String when);

  /// No description provided for @commonLoading.
  ///
  /// In en, this message translates to:
  /// **'Loading…'**
  String get commonLoading;

  /// No description provided for @syncSelectExercises.
  ///
  /// In en, this message translates to:
  /// **'Select exercises…'**
  String get syncSelectExercises;

  /// No description provided for @syncSelectIngredients.
  ///
  /// In en, this message translates to:
  /// **'Select ingredients…'**
  String get syncSelectIngredients;

  /// No description provided for @syncNoExercisesOnServer.
  ///
  /// In en, this message translates to:
  /// **'No exercises on server'**
  String get syncNoExercisesOnServer;

  /// No description provided for @syncNoIngredientsOnServer.
  ///
  /// In en, this message translates to:
  /// **'No ingredients on server'**
  String get syncNoIngredientsOnServer;

  /// No description provided for @syncSelectServerExercises.
  ///
  /// In en, this message translates to:
  /// **'Select server exercises'**
  String get syncSelectServerExercises;

  /// No description provided for @syncSearchServerExercises.
  ///
  /// In en, this message translates to:
  /// **'Search server exercises'**
  String get syncSearchServerExercises;

  /// No description provided for @syncSelectServerIngredients.
  ///
  /// In en, this message translates to:
  /// **'Select server ingredients'**
  String get syncSelectServerIngredients;

  /// No description provided for @syncSearchServerIngredients.
  ///
  /// In en, this message translates to:
  /// **'Search server ingredients'**
  String get syncSearchServerIngredients;

  /// No description provided for @syncRefreshList.
  ///
  /// In en, this message translates to:
  /// **'Refresh list'**
  String get syncRefreshList;

  /// No description provided for @syncCouldNotPush.
  ///
  /// In en, this message translates to:
  /// **'Could not push {entity} — {reason}'**
  String syncCouldNotPush(String entity, String reason);

  /// No description provided for @syncCouldNotPull.
  ///
  /// In en, this message translates to:
  /// **'Could not pull {entity} — {reason}'**
  String syncCouldNotPull(String entity, String reason);

  /// No description provided for @syncUnknownError.
  ///
  /// In en, this message translates to:
  /// **'unknown error'**
  String get syncUnknownError;

  /// No description provided for @syncPulledWithErrors.
  ///
  /// In en, this message translates to:
  /// **'Pulled with errors: {entities}'**
  String syncPulledWithErrors(String entities);

  /// No description provided for @syncRelatedExercises.
  ///
  /// In en, this message translates to:
  /// **'Exercises (related)'**
  String get syncRelatedExercises;

  /// No description provided for @syncPushEntity.
  ///
  /// In en, this message translates to:
  /// **'Push {entity}'**
  String syncPushEntity(String entity);

  /// No description provided for @syncPullEntity.
  ///
  /// In en, this message translates to:
  /// **'Pull {entity}'**
  String syncPullEntity(String entity);

  /// No description provided for @syncExerciseUpdates.
  ///
  /// In en, this message translates to:
  /// **'Update exercises on this phone'**
  String get syncExerciseUpdates;

  /// No description provided for @syncPushAll.
  ///
  /// In en, this message translates to:
  /// **'Push all'**
  String get syncPushAll;

  /// No description provided for @syncPullAll.
  ///
  /// In en, this message translates to:
  /// **'Pull all'**
  String get syncPullAll;

  /// No description provided for @syncEntityTags.
  ///
  /// In en, this message translates to:
  /// **'Tags'**
  String get syncEntityTags;

  /// No description provided for @syncEntityExercises.
  ///
  /// In en, this message translates to:
  /// **'Exercises'**
  String get syncEntityExercises;

  /// No description provided for @syncEntityTasks.
  ///
  /// In en, this message translates to:
  /// **'Tasks'**
  String get syncEntityTasks;

  /// No description provided for @syncEntityNotes.
  ///
  /// In en, this message translates to:
  /// **'Notes'**
  String get syncEntityNotes;

  /// No description provided for @syncEntityGoals.
  ///
  /// In en, this message translates to:
  /// **'Goals'**
  String get syncEntityGoals;

  /// No description provided for @syncEntityWorkouts.
  ///
  /// In en, this message translates to:
  /// **'Workouts'**
  String get syncEntityWorkouts;

  /// No description provided for @syncEntityTemplates.
  ///
  /// In en, this message translates to:
  /// **'Templates'**
  String get syncEntityTemplates;

  /// No description provided for @syncEntityStores.
  ///
  /// In en, this message translates to:
  /// **'Stores'**
  String get syncEntityStores;

  /// No description provided for @syncEntityIngredients.
  ///
  /// In en, this message translates to:
  /// **'Ingredients'**
  String get syncEntityIngredients;

  /// No description provided for @syncEntityFoods.
  ///
  /// In en, this message translates to:
  /// **'Foods'**
  String get syncEntityFoods;

  /// No description provided for @syncEntityMeals.
  ///
  /// In en, this message translates to:
  /// **'Meals'**
  String get syncEntityMeals;

  /// No description provided for @syncEntityBody.
  ///
  /// In en, this message translates to:
  /// **'Body'**
  String get syncEntityBody;

  /// No description provided for @syncEntityBudget.
  ///
  /// In en, this message translates to:
  /// **'Budget'**
  String get syncEntityBudget;

  /// No description provided for @syncEntityTransactions.
  ///
  /// In en, this message translates to:
  /// **'Transactions'**
  String get syncEntityTransactions;

  /// No description provided for @syncEntityReceipts.
  ///
  /// In en, this message translates to:
  /// **'Receipts'**
  String get syncEntityReceipts;

  /// No description provided for @syncEntitySettings.
  ///
  /// In en, this message translates to:
  /// **'Settings'**
  String get syncEntitySettings;

  /// No description provided for @syncEntityProfile.
  ///
  /// In en, this message translates to:
  /// **'Profile'**
  String get syncEntityProfile;

  /// No description provided for @syncBackupFormatHint.
  ///
  /// In en, this message translates to:
  /// **'JSON → .json.gz (compressed, filtered by selection)'**
  String get syncBackupFormatHint;

  /// No description provided for @syncBackupGroupsSelected.
  ///
  /// In en, this message translates to:
  /// **'{selected}/{total} groups — applies to both Export and Import'**
  String syncBackupGroupsSelected(int selected, int total);

  /// No description provided for @syncExport.
  ///
  /// In en, this message translates to:
  /// **'Export'**
  String get syncExport;

  /// No description provided for @syncImport.
  ///
  /// In en, this message translates to:
  /// **'Import'**
  String get syncImport;

  /// No description provided for @syncSelectOneGroup.
  ///
  /// In en, this message translates to:
  /// **'Select at least one group'**
  String get syncSelectOneGroup;

  /// No description provided for @syncExportJson.
  ///
  /// In en, this message translates to:
  /// **'Export JSON ({count})'**
  String syncExportJson(int count);

  /// No description provided for @syncImportJson.
  ///
  /// In en, this message translates to:
  /// **'Import JSON'**
  String get syncImportJson;

  /// No description provided for @syncServerCopy.
  ///
  /// In en, this message translates to:
  /// **'Server copy'**
  String get syncServerCopy;

  /// No description provided for @syncServerCopyHint.
  ///
  /// In en, this message translates to:
  /// **'Upload a compressed JSON backup, or restore the one stored on the computer'**
  String get syncServerCopyHint;

  /// No description provided for @syncBackUpToServer.
  ///
  /// In en, this message translates to:
  /// **'Back up to server'**
  String get syncBackUpToServer;

  /// No description provided for @syncRestoreFromServer.
  ///
  /// In en, this message translates to:
  /// **'Restore from server'**
  String get syncRestoreFromServer;

  /// No description provided for @syncReplaceLocalTitle.
  ///
  /// In en, this message translates to:
  /// **'Replace local data?'**
  String get syncReplaceLocalTitle;

  /// No description provided for @syncReplaceFromServerBody.
  ///
  /// In en, this message translates to:
  /// **'Importing will delete the existing rows in every backed-up group and restore the copy stored on the server.'**
  String get syncReplaceFromServerBody;

  /// No description provided for @syncReplaceFromFileBody.
  ///
  /// In en, this message translates to:
  /// **'Importing will delete the existing rows in these groups and restore the backup: {groups}.'**
  String syncReplaceFromFileBody(String groups);

  /// No description provided for @syncEntityCurrencies.
  ///
  /// In en, this message translates to:
  /// **'Currencies'**
  String get syncEntityCurrencies;

  /// No description provided for @syncNotConfiguredOpenHub.
  ///
  /// In en, this message translates to:
  /// **'Sync server not configured — open Sync & Backup to set URL'**
  String get syncNotConfiguredOpenHub;

  /// No description provided for @syncTimeoutWithSeconds.
  ///
  /// In en, this message translates to:
  /// **'Server not reachable — check URL/key or increase timeout in Settings → Advanced ({seconds}s)'**
  String syncTimeoutWithSeconds(int seconds);

  /// No description provided for @commonOpen.
  ///
  /// In en, this message translates to:
  /// **'Open'**
  String get commonOpen;

  /// No description provided for @syncNow.
  ///
  /// In en, this message translates to:
  /// **'Sync now'**
  String get syncNow;

  /// No description provided for @syncNowHint.
  ///
  /// In en, this message translates to:
  /// **'Sends your changes, then fetches the server’s'**
  String get syncNowHint;

  /// No description provided for @syncStep.
  ///
  /// In en, this message translates to:
  /// **'Syncing {entity}…'**
  String syncStep(String entity);

  /// No description provided for @syncYourData.
  ///
  /// In en, this message translates to:
  /// **'Your data'**
  String get syncYourData;

  /// No description provided for @syncShowAll.
  ///
  /// In en, this message translates to:
  /// **'Show all {count}'**
  String syncShowAll(int count);

  /// No description provided for @syncShowLess.
  ///
  /// In en, this message translates to:
  /// **'Show less'**
  String get syncShowLess;

  /// No description provided for @syncLibraryTitle.
  ///
  /// In en, this message translates to:
  /// **'Library on the server'**
  String get syncLibraryTitle;

  /// No description provided for @syncLibraryHint.
  ///
  /// In en, this message translates to:
  /// **'Nothing downloads on its own. Pick what you want on this phone.'**
  String get syncLibraryHint;

  /// No description provided for @syncOnPhoneCount.
  ///
  /// In en, this message translates to:
  /// **'{count} on this phone'**
  String syncOnPhoneCount(int count);

  /// No description provided for @syncBrowse.
  ///
  /// In en, this message translates to:
  /// **'Browse'**
  String get syncBrowse;

  /// No description provided for @syncBackups.
  ///
  /// In en, this message translates to:
  /// **'Backups'**
  String get syncBackups;

  /// No description provided for @syncBackupsSubtitle.
  ///
  /// In en, this message translates to:
  /// **'File export · server copy · restore'**
  String get syncBackupsSubtitle;

  /// No description provided for @syncServerSheetTitle.
  ///
  /// In en, this message translates to:
  /// **'Server'**
  String get syncServerSheetTitle;

  /// No description provided for @syncStatusConnected.
  ///
  /// In en, this message translates to:
  /// **'{server} · connected'**
  String syncStatusConnected(String server);

  /// No description provided for @syncStatusOffline.
  ///
  /// In en, this message translates to:
  /// **'{server} · not reachable'**
  String syncStatusOffline(String server);

  /// No description provided for @syncStatusChecking.
  ///
  /// In en, this message translates to:
  /// **'{server} · checking…'**
  String syncStatusChecking(String server);

  /// No description provided for @syncNoServerYet.
  ///
  /// In en, this message translates to:
  /// **'No server yet'**
  String get syncNoServerYet;

  /// No description provided for @syncRescanQr.
  ///
  /// In en, this message translates to:
  /// **'Rescan QR code'**
  String get syncRescanQr;

  /// No description provided for @syncRescanQrHint.
  ///
  /// In en, this message translates to:
  /// **'Use when the computer’s address or key changed. Replaces this server’s URL and key.'**
  String get syncRescanQrHint;

  /// No description provided for @syncRescanQrTooltip.
  ///
  /// In en, this message translates to:
  /// **'Rescan server QR code'**
  String get syncRescanQrTooltip;

  /// No description provided for @syncTestConnection.
  ///
  /// In en, this message translates to:
  /// **'Test connection'**
  String get syncTestConnection;

  /// No description provided for @syncAddServerByHand.
  ///
  /// In en, this message translates to:
  /// **'Add a server by hand'**
  String get syncAddServerByHand;

  /// No description provided for @syncServerUpdated.
  ///
  /// In en, this message translates to:
  /// **'Server updated'**
  String get syncServerUpdated;

  /// No description provided for @syncSendToServer.
  ///
  /// In en, this message translates to:
  /// **'Send to server'**
  String get syncSendToServer;

  /// No description provided for @syncGetFromServer.
  ///
  /// In en, this message translates to:
  /// **'Get from server'**
  String get syncGetFromServer;

  /// No description provided for @syncRescan.
  ///
  /// In en, this message translates to:
  /// **'Rescan'**
  String get syncRescan;

  /// No description provided for @syncCantReach.
  ///
  /// In en, this message translates to:
  /// **'Can’t reach {server}'**
  String syncCantReach(String server);

  /// No description provided for @syncCantReachHint.
  ///
  /// In en, this message translates to:
  /// **'Your data stays on this phone. Rescan if the computer’s address changed.'**
  String get syncCantReachHint;

  /// No description provided for @syncBackup.
  ///
  /// In en, this message translates to:
  /// **'Backup'**
  String get syncBackup;

  /// No description provided for @commonError.
  ///
  /// In en, this message translates to:
  /// **'Error'**
  String get commonError;

  /// No description provided for @dashboardStableTrend.
  ///
  /// In en, this message translates to:
  /// **'Stable trend'**
  String get dashboardStableTrend;

  /// No description provided for @dashboardTrendingDown.
  ///
  /// In en, this message translates to:
  /// **'→ trending down'**
  String get dashboardTrendingDown;

  /// No description provided for @dashboardTrendingUp.
  ///
  /// In en, this message translates to:
  /// **'→ trending up'**
  String get dashboardTrendingUp;

  /// No description provided for @dashboardDelta7d.
  ///
  /// In en, this message translates to:
  /// **'{delta} (7d)'**
  String dashboardDelta7d(String delta);

  /// No description provided for @dashboardDelta30d.
  ///
  /// In en, this message translates to:
  /// **'{delta} (30d)'**
  String dashboardDelta30d(String delta);

  /// No description provided for @dashboardToday.
  ///
  /// In en, this message translates to:
  /// **'Today'**
  String get dashboardToday;

  /// No description provided for @budgetRecent.
  ///
  /// In en, this message translates to:
  /// **'Recent'**
  String get budgetRecent;

  /// No description provided for @settingsSync.
  ///
  /// In en, this message translates to:
  /// **'Sync'**
  String get settingsSync;

  /// No description provided for @settingsSyncSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Servers & backup — open Sync & Backup'**
  String get settingsSyncSubtitle;

  /// No description provided for @selectSheetTitle.
  ///
  /// In en, this message translates to:
  /// **'Select'**
  String get selectSheetTitle;

  /// No description provided for @selectSheetCount.
  ///
  /// In en, this message translates to:
  /// **'{count} items'**
  String selectSheetCount(int count);

  /// No description provided for @selectSheetSelectAll.
  ///
  /// In en, this message translates to:
  /// **'Select all'**
  String get selectSheetSelectAll;

  /// No description provided for @selectSheetSyncSelected.
  ///
  /// In en, this message translates to:
  /// **'Sync selected ({count})'**
  String selectSheetSyncSelected(int count);

  /// No description provided for @wizardSkip.
  ///
  /// In en, this message translates to:
  /// **'Skip'**
  String get wizardSkip;

  /// No description provided for @wizardDone.
  ///
  /// In en, this message translates to:
  /// **'Done'**
  String get wizardDone;

  /// No description provided for @ingredientOffApply.
  ///
  /// In en, this message translates to:
  /// **'Apply to form'**
  String get ingredientOffApply;

  /// No description provided for @ingredientOffImport.
  ///
  /// In en, this message translates to:
  /// **'Save to server & apply'**
  String get ingredientOffImport;

  /// No description provided for @ingredientOffShare.
  ///
  /// In en, this message translates to:
  /// **'Share OpenFoodFacts link'**
  String get ingredientOffShare;

  /// No description provided for @workoutStartedNoNotification.
  ///
  /// In en, this message translates to:
  /// **'Workout started, but the notification could not be shown. Allow notifications and set battery to Unrestricted.'**
  String get workoutStartedNoNotification;

  /// No description provided for @syncQrInvalid.
  ///
  /// In en, this message translates to:
  /// **'Invalid QR — expected {payload}'**
  String syncQrInvalid(String payload);

  /// No description provided for @syncQrHint.
  ///
  /// In en, this message translates to:
  /// **'Point camera at QR with {payload}'**
  String syncQrHint(String payload);

  /// No description provided for @dashboardNutrition.
  ///
  /// In en, this message translates to:
  /// **'Nutrition'**
  String get dashboardNutrition;

  /// No description provided for @dashboardTasks.
  ///
  /// In en, this message translates to:
  /// **'Tasks'**
  String get dashboardTasks;

  /// No description provided for @dashboardTraining.
  ///
  /// In en, this message translates to:
  /// **'Training'**
  String get dashboardTraining;

  /// No description provided for @dashboardWeight.
  ///
  /// In en, this message translates to:
  /// **'Weight'**
  String get dashboardWeight;

  /// No description provided for @dashboardMoney.
  ///
  /// In en, this message translates to:
  /// **'Money'**
  String get dashboardMoney;

  /// No description provided for @dashboardKcalLeft.
  ///
  /// In en, this message translates to:
  /// **'{count} left'**
  String dashboardKcalLeft(int count);

  /// No description provided for @dashboardKcalOver.
  ///
  /// In en, this message translates to:
  /// **'{count} over'**
  String dashboardKcalOver(int count);

  /// No description provided for @dashboardNoMealsToday.
  ///
  /// In en, this message translates to:
  /// **'Nothing logged yet today.'**
  String get dashboardNoMealsToday;

  /// No description provided for @dashboardLogMeal.
  ///
  /// In en, this message translates to:
  /// **'Log meal'**
  String get dashboardLogMeal;

  /// No description provided for @dashboardTasksDone.
  ///
  /// In en, this message translates to:
  /// **'{done} of {total} done'**
  String dashboardTasksDone(int done, int total);

  /// No description provided for @dashboardTasksMore.
  ///
  /// In en, this message translates to:
  /// **'+{count} more'**
  String dashboardTasksMore(int count);

  /// No description provided for @dashboardNoTasksToday.
  ///
  /// In en, this message translates to:
  /// **'Nothing planned for today.'**
  String get dashboardNoTasksToday;

  /// No description provided for @dashboardThisWeek.
  ///
  /// In en, this message translates to:
  /// **'This week'**
  String get dashboardThisWeek;

  /// No description provided for @dashboardStartedAt.
  ///
  /// In en, this message translates to:
  /// **'Started {time}'**
  String dashboardStartedAt(String time);

  /// No description provided for @dashboardContinue.
  ///
  /// In en, this message translates to:
  /// **'Continue'**
  String get dashboardContinue;

  /// No description provided for @dashboardGoalsActive.
  ///
  /// In en, this message translates to:
  /// **'{count} active'**
  String dashboardGoalsActive(int count);

  /// No description provided for @dashboardGoalsEmptyHint.
  ///
  /// In en, this message translates to:
  /// **'No goals yet. Track a lift, a saving target or a distance.'**
  String get dashboardGoalsEmptyHint;

  /// No description provided for @dashboardSetGoal.
  ///
  /// In en, this message translates to:
  /// **'Set a goal'**
  String get dashboardSetGoal;

  /// No description provided for @dashboardNoAccounts.
  ///
  /// In en, this message translates to:
  /// **'No accounts yet. They arrive from the server when you sync.'**
  String get dashboardNoAccounts;

  /// No description provided for @dashboardSpent.
  ///
  /// In en, this message translates to:
  /// **'spent'**
  String get dashboardSpent;

  /// No description provided for @dashboardIncome.
  ///
  /// In en, this message translates to:
  /// **'Income {amount}'**
  String dashboardIncome(String amount);

  /// No description provided for @syncSending.
  ///
  /// In en, this message translates to:
  /// **'Sending {entity}…'**
  String syncSending(String entity);

  /// No description provided for @syncFetching.
  ///
  /// In en, this message translates to:
  /// **'Fetching {entity}…'**
  String syncFetching(String entity);

  /// No description provided for @syncOpen.
  ///
  /// In en, this message translates to:
  /// **'Open Sync'**
  String get syncOpen;

  /// No description provided for @settingsDashboard.
  ///
  /// In en, this message translates to:
  /// **'Dashboard'**
  String get settingsDashboard;

  /// No description provided for @settingsDashboardSubtitle.
  ///
  /// In en, this message translates to:
  /// **'Cards and their order'**
  String get settingsDashboardSubtitle;

  /// No description provided for @settingsDashboardHint.
  ///
  /// In en, this message translates to:
  /// **'Drag to reorder. Switched-off cards are hidden.'**
  String get settingsDashboardHint;

  /// No description provided for @settingsResetOrder.
  ///
  /// In en, this message translates to:
  /// **'Reset to default'**
  String get settingsResetOrder;

  /// No description provided for @settingsSearch.
  ///
  /// In en, this message translates to:
  /// **'Search settings'**
  String get settingsSearch;

  /// No description provided for @settingsNoResults.
  ///
  /// In en, this message translates to:
  /// **'No settings match “{query}”'**
  String settingsNoResults(String query);

  /// No description provided for @settingsMore.
  ///
  /// In en, this message translates to:
  /// **'More'**
  String get settingsMore;

  /// No description provided for @settingsPalettes.
  ///
  /// In en, this message translates to:
  /// **'Palettes'**
  String get settingsPalettes;

  /// No description provided for @settingsGeneral.
  ///
  /// In en, this message translates to:
  /// **'General'**
  String get settingsGeneral;

  /// No description provided for @trainingTitle.
  ///
  /// In en, this message translates to:
  /// **'Training'**
  String get trainingTitle;

  /// No description provided for @trainingRecent.
  ///
  /// In en, this message translates to:
  /// **'Recent'**
  String get trainingRecent;

  /// No description provided for @trainingAll.
  ///
  /// In en, this message translates to:
  /// **'All'**
  String get trainingAll;

  /// No description provided for @trainingStart.
  ///
  /// In en, this message translates to:
  /// **'Start'**
  String get trainingStart;

  /// No description provided for @trainingStartAgain.
  ///
  /// In en, this message translates to:
  /// **'Start again'**
  String get trainingStartAgain;

  /// No description provided for @trainingNew.
  ///
  /// In en, this message translates to:
  /// **'New'**
  String get trainingNew;

  /// No description provided for @trainingNewWorkout.
  ///
  /// In en, this message translates to:
  /// **'New workout'**
  String get trainingNewWorkout;

  /// No description provided for @trainingNoWorkouts.
  ///
  /// In en, this message translates to:
  /// **'Your workouts will show here once you finish one. Start one with +.'**
  String get trainingNoWorkouts;

  /// No description provided for @trainingNoTemplates.
  ///
  /// In en, this message translates to:
  /// **'Save any workout as a template from its ⋮ menu.'**
  String get trainingNoTemplates;

  /// No description provided for @trainingLastDone.
  ///
  /// In en, this message translates to:
  /// **'last {day} · ×{count}'**
  String trainingLastDone(String day, int count);

  /// No description provided for @trainingLast.
  ///
  /// In en, this message translates to:
  /// **'last {day}'**
  String trainingLast(String day);

  /// No description provided for @trainingNeverDone.
  ///
  /// In en, this message translates to:
  /// **'not done yet'**
  String get trainingNeverDone;

  /// No description provided for @trainingTemplateSize.
  ///
  /// In en, this message translates to:
  /// **'{exercises} ex · {sets} sets'**
  String trainingTemplateSize(int exercises, int sets);

  /// No description provided for @trainingRunningFor.
  ///
  /// In en, this message translates to:
  /// **'{minutes} min so far'**
  String trainingRunningFor(int minutes);

  /// No description provided for @trainingWorkouts.
  ///
  /// In en, this message translates to:
  /// **'Workouts'**
  String get trainingWorkouts;

  /// No description provided for @trainingSearchWorkouts.
  ///
  /// In en, this message translates to:
  /// **'Search workouts'**
  String get trainingSearchWorkouts;

  /// No description provided for @trainingAllTime.
  ///
  /// In en, this message translates to:
  /// **'All'**
  String get trainingAllTime;

  /// No description provided for @trainingRange.
  ///
  /// In en, this message translates to:
  /// **'Range'**
  String get trainingRange;

  /// No description provided for @trainingLastDays.
  ///
  /// In en, this message translates to:
  /// **'Last {count} days'**
  String trainingLastDays(int count);

  /// No description provided for @trainingLastMonths.
  ///
  /// In en, this message translates to:
  /// **'Last {count} months'**
  String trainingLastMonths(int count);

  /// No description provided for @trainingThisYear.
  ///
  /// In en, this message translates to:
  /// **'This year'**
  String get trainingThisYear;

  /// No description provided for @trainingPickDates.
  ///
  /// In en, this message translates to:
  /// **'Pick dates'**
  String get trainingPickDates;

  /// No description provided for @trainingNoMatchTitle.
  ///
  /// In en, this message translates to:
  /// **'No workouts here'**
  String get trainingNoMatchTitle;

  /// No description provided for @trainingNoMatchBody.
  ///
  /// In en, this message translates to:
  /// **'Try another month or range.'**
  String get trainingNoMatchBody;

  /// No description provided for @trainingCascadeExercises.
  ///
  /// In en, this message translates to:
  /// **'Exercises'**
  String get trainingCascadeExercises;

  /// No description provided for @trainingCascadeSets.
  ///
  /// In en, this message translates to:
  /// **'Planned sets'**
  String get trainingCascadeSets;

  /// No description provided for @trainingSearchTemplates.
  ///
  /// In en, this message translates to:
  /// **'Search templates'**
  String get trainingSearchTemplates;

  /// No description provided for @workoutDetailPrLine.
  ///
  /// In en, this message translates to:
  /// **'{count} PR · {detail}'**
  String workoutDetailPrLine(int count, String detail);

  /// No description provided for @workoutDetailVsLast.
  ///
  /// In en, this message translates to:
  /// **'{change} vs last time'**
  String workoutDetailVsLast(String change);

  /// No description provided for @workoutDetailTime.
  ///
  /// In en, this message translates to:
  /// **'Time'**
  String get workoutDetailTime;

  /// No description provided for @workoutDetailSets.
  ///
  /// In en, this message translates to:
  /// **'Sets'**
  String get workoutDetailSets;

  /// No description provided for @workoutDetailAvgRest.
  ///
  /// In en, this message translates to:
  /// **'Avg rest'**
  String get workoutDetailAvgRest;

  /// No description provided for @workoutDetailBurned.
  ///
  /// In en, this message translates to:
  /// **'Burned'**
  String get workoutDetailBurned;

  /// No description provided for @workoutDetailSaveTemplate.
  ///
  /// In en, this message translates to:
  /// **'Save as template'**
  String get workoutDetailSaveTemplate;

  /// No description provided for @workoutDetailOther.
  ///
  /// In en, this message translates to:
  /// **'Other'**
  String get workoutDetailOther;

  /// No description provided for @workoutDetailDelete.
  ///
  /// In en, this message translates to:
  /// **'Delete workout'**
  String get workoutDetailDelete;

  /// No description provided for @workoutDetailDeleteConsequence.
  ///
  /// In en, this message translates to:
  /// **'Also removes {count} logged sets'**
  String workoutDetailDeleteConsequence(int count);

  /// No description provided for @workoutDetailFromTemplate.
  ///
  /// In en, this message translates to:
  /// **'From template {name}'**
  String workoutDetailFromTemplate(String name);

  /// No description provided for @workoutDetailSetsDone.
  ///
  /// In en, this message translates to:
  /// **'{count} sets'**
  String workoutDetailSetsDone(int count);

  /// No description provided for @workoutDetailAvgRestShort.
  ///
  /// In en, this message translates to:
  /// **'avg rest {rest}'**
  String workoutDetailAvgRestShort(String rest);

  /// No description provided for @workoutDetailNotDone.
  ///
  /// In en, this message translates to:
  /// **'Not done'**
  String get workoutDetailNotDone;

  /// No description provided for @trainingCascadeSetsDone.
  ///
  /// In en, this message translates to:
  /// **'Logged sets'**
  String get trainingCascadeSetsDone;

  /// No description provided for @exerciseFilterShow.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =1{Show 1 exercise} other{Show {count} exercises}}'**
  String exerciseFilterShow(int count);

  /// No description provided for @exerciseDetailChartWeight.
  ///
  /// In en, this message translates to:
  /// **'Weight'**
  String get exerciseDetailChartWeight;

  /// No description provided for @exerciseDetailChartReps.
  ///
  /// In en, this message translates to:
  /// **'Reps'**
  String get exerciseDetailChartReps;

  /// No description provided for @exerciseDetailChartVolume.
  ///
  /// In en, this message translates to:
  /// **'Volume'**
  String get exerciseDetailChartVolume;

  /// No description provided for @exerciseDetailChartDuration.
  ///
  /// In en, this message translates to:
  /// **'Duration'**
  String get exerciseDetailChartDuration;

  /// No description provided for @exerciseDetailSessions.
  ///
  /// In en, this message translates to:
  /// **'Sessions'**
  String get exerciseDetailSessions;

  /// No description provided for @exerciseDetailBest.
  ///
  /// In en, this message translates to:
  /// **'Best'**
  String get exerciseDetailBest;

  /// No description provided for @exerciseDetailLast.
  ///
  /// In en, this message translates to:
  /// **'Last'**
  String get exerciseDetailLast;

  /// No description provided for @exerciseDetailSessionCount.
  ///
  /// In en, this message translates to:
  /// **'Sessions'**
  String get exerciseDetailSessionCount;

  /// No description provided for @exerciseDetailSince.
  ///
  /// In en, this message translates to:
  /// **'since {date}'**
  String exerciseDetailSince(String date);

  /// No description provided for @exerciseDetailMuscles.
  ///
  /// In en, this message translates to:
  /// **'Muscles'**
  String get exerciseDetailMuscles;

  /// No description provided for @exerciseDetailDelete.
  ///
  /// In en, this message translates to:
  /// **'Delete exercise'**
  String get exerciseDetailDelete;

  /// No description provided for @macroProtein.
  ///
  /// In en, this message translates to:
  /// **'Protein'**
  String get macroProtein;

  /// No description provided for @macroCarbs.
  ///
  /// In en, this message translates to:
  /// **'Carbs'**
  String get macroCarbs;

  /// No description provided for @macroFat.
  ///
  /// In en, this message translates to:
  /// **'Fat'**
  String get macroFat;

  /// No description provided for @macroFiber.
  ///
  /// In en, this message translates to:
  /// **'Fiber'**
  String get macroFiber;

  /// No description provided for @macroSodium.
  ///
  /// In en, this message translates to:
  /// **'Sodium'**
  String get macroSodium;

  /// No description provided for @macroSugar.
  ///
  /// In en, this message translates to:
  /// **'Sugar'**
  String get macroSugar;

  /// No description provided for @foodHistoryFoods.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =1{1 food} other{{count} foods}}'**
  String foodHistoryFoods(int count);

  /// No description provided for @foodHistoryEditMeal.
  ///
  /// In en, this message translates to:
  /// **'Edit meal'**
  String get foodHistoryEditMeal;

  /// No description provided for @foodHistoryLogAgain.
  ///
  /// In en, this message translates to:
  /// **'Log again now'**
  String get foodHistoryLogAgain;

  /// No description provided for @foodHistoryLoggedAgain.
  ///
  /// In en, this message translates to:
  /// **'Logged again · {kcal} kcal'**
  String foodHistoryLoggedAgain(int kcal);

  /// No description provided for @foodHistorySearch.
  ///
  /// In en, this message translates to:
  /// **'Search foods'**
  String get foodHistorySearch;

  /// No description provided for @foodHistoryNoMatchTitle.
  ///
  /// In en, this message translates to:
  /// **'No meals here'**
  String get foodHistoryNoMatchTitle;

  /// No description provided for @foodHistoryNoMatchBody.
  ///
  /// In en, this message translates to:
  /// **'Try another month, range or search.'**
  String get foodHistoryNoMatchBody;

  /// No description provided for @mealEditBarcodeUnknown.
  ///
  /// In en, this message translates to:
  /// **'No ingredient has barcode {code}'**
  String mealEditBarcodeUnknown(String code);

  /// No description provided for @mealEditItemName.
  ///
  /// In en, this message translates to:
  /// **'Meal'**
  String get mealEditItemName;

  /// No description provided for @mealEditDelete.
  ///
  /// In en, this message translates to:
  /// **'Delete meal'**
  String get mealEditDelete;

  /// No description provided for @mealEditDay.
  ///
  /// In en, this message translates to:
  /// **'day {eaten} kcal'**
  String mealEditDay(String eaten);

  /// No description provided for @mealEditDayOf.
  ///
  /// In en, this message translates to:
  /// **'day {eaten} / {target}'**
  String mealEditDayOf(String eaten, String target);

  /// No description provided for @mealEditSearch.
  ///
  /// In en, this message translates to:
  /// **'Add food'**
  String get mealEditSearch;

  /// No description provided for @mealEditScan.
  ///
  /// In en, this message translates to:
  /// **'Scan barcode'**
  String get mealEditScan;

  /// No description provided for @mealEditNoMatch.
  ///
  /// In en, this message translates to:
  /// **'No food matches'**
  String get mealEditNoMatch;

  /// No description provided for @mealEditRecent.
  ///
  /// In en, this message translates to:
  /// **'Recent'**
  String get mealEditRecent;

  /// No description provided for @mealEditRecipe.
  ///
  /// In en, this message translates to:
  /// **'Recipe'**
  String get mealEditRecipe;

  /// No description provided for @mealEditLast.
  ///
  /// In en, this message translates to:
  /// **'last {grams} g'**
  String mealEditLast(String grams);

  /// No description provided for @mealEditPer100.
  ///
  /// In en, this message translates to:
  /// **'{kcal} kcal/100 g'**
  String mealEditPer100(int kcal);

  /// No description provided for @recipeSearch.
  ///
  /// In en, this message translates to:
  /// **'Search recipes'**
  String get recipeSearch;

  /// No description provided for @recipeSortNewest.
  ///
  /// In en, this message translates to:
  /// **'Newest'**
  String get recipeSortNewest;

  /// No description provided for @recipeSortName.
  ///
  /// In en, this message translates to:
  /// **'Name'**
  String get recipeSortName;

  /// No description provided for @recipeSortKcal.
  ///
  /// In en, this message translates to:
  /// **'kcal'**
  String get recipeSortKcal;

  /// No description provided for @recipeCooked.
  ///
  /// In en, this message translates to:
  /// **'{grams} g cooked'**
  String recipeCooked(String grams);

  /// No description provided for @recipeEaten.
  ///
  /// In en, this message translates to:
  /// **'{grams} g eaten'**
  String recipeEaten(String grams);

  /// No description provided for @recipeLeft.
  ///
  /// In en, this message translates to:
  /// **'{grams} g left'**
  String recipeLeft(String grams);

  /// No description provided for @recipeNoneEaten.
  ///
  /// In en, this message translates to:
  /// **'{grams} g · none eaten yet'**
  String recipeNoneEaten(String grams);

  /// No description provided for @recipeAllEaten.
  ///
  /// In en, this message translates to:
  /// **'All eaten'**
  String get recipeAllEaten;

  /// No description provided for @recipeFinished.
  ///
  /// In en, this message translates to:
  /// **'Finished'**
  String get recipeFinished;

  /// No description provided for @recipeMarkFinished.
  ///
  /// In en, this message translates to:
  /// **'Mark as finished'**
  String get recipeMarkFinished;

  /// No description provided for @recipeMarkUnfinished.
  ///
  /// In en, this message translates to:
  /// **'Not finished'**
  String get recipeMarkUnfinished;

  /// No description provided for @recipeMarkedFinished.
  ///
  /// In en, this message translates to:
  /// **'\"{name}\" marked as finished'**
  String recipeMarkedFinished(String name);

  /// No description provided for @recipeMarkedUnfinished.
  ///
  /// In en, this message translates to:
  /// **'\"{name}\" is no longer finished'**
  String recipeMarkedUnfinished(String name);

  /// No description provided for @recipeFilterActive.
  ///
  /// In en, this message translates to:
  /// **'Active'**
  String get recipeFilterActive;

  /// No description provided for @recipeFilterAll.
  ///
  /// In en, this message translates to:
  /// **'All'**
  String get recipeFilterAll;

  /// No description provided for @recipeEdit.
  ///
  /// In en, this message translates to:
  /// **'Edit recipe'**
  String get recipeEdit;

  /// No description provided for @recipeMissingIngredient.
  ///
  /// In en, this message translates to:
  /// **'Missing ingredient'**
  String get recipeMissingIngredient;

  /// No description provided for @recipeColIngredient.
  ///
  /// In en, this message translates to:
  /// **'Ingredient'**
  String get recipeColIngredient;

  /// No description provided for @recipeTypeIngredient.
  ///
  /// In en, this message translates to:
  /// **'Type an ingredient…'**
  String get recipeTypeIngredient;

  /// No description provided for @recipeRaw.
  ///
  /// In en, this message translates to:
  /// **'Raw'**
  String get recipeRaw;

  /// No description provided for @recipePer100.
  ///
  /// In en, this message translates to:
  /// **'/100 g'**
  String get recipePer100;

  /// No description provided for @recipeYield.
  ///
  /// In en, this message translates to:
  /// **'yield {percent}%'**
  String recipeYield(int percent);

  /// No description provided for @recipeDelete.
  ///
  /// In en, this message translates to:
  /// **'Delete recipe'**
  String get recipeDelete;

  /// No description provided for @recipeDeleteConsequence.
  ///
  /// In en, this message translates to:
  /// **'Meals already logged keep it'**
  String get recipeDeleteConsequence;

  /// No description provided for @recipeCookedWeight.
  ///
  /// In en, this message translates to:
  /// **'Cooked weight'**
  String get recipeCookedWeight;

  /// No description provided for @ingredientSearchCount.
  ///
  /// In en, this message translates to:
  /// **'Search {count} ingredients'**
  String ingredientSearchCount(int count);

  /// No description provided for @ingredientTabNutrition.
  ///
  /// In en, this message translates to:
  /// **'Nutrition'**
  String get ingredientTabNutrition;

  /// No description provided for @ingredientPer100.
  ///
  /// In en, this message translates to:
  /// **'per 100 g'**
  String get ingredientPer100;

  /// No description provided for @ingredientCalories.
  ///
  /// In en, this message translates to:
  /// **'Calories'**
  String get ingredientCalories;

  /// No description provided for @ingredientOfWhichSugar.
  ///
  /// In en, this message translates to:
  /// **'of which sugar'**
  String get ingredientOfWhichSugar;

  /// No description provided for @ingredientDelete.
  ///
  /// In en, this message translates to:
  /// **'Delete ingredient'**
  String get ingredientDelete;

  /// No description provided for @ingredientDeleteConsequence.
  ///
  /// In en, this message translates to:
  /// **'Recipes and past meals keep it'**
  String get ingredientDeleteConsequence;

  /// No description provided for @moneyTransferTo.
  ///
  /// In en, this message translates to:
  /// **'Transfer to {account}'**
  String moneyTransferTo(String account);

  /// No description provided for @moneyTransferFrom.
  ///
  /// In en, this message translates to:
  /// **'Transfer from {account}'**
  String moneyTransferFrom(String account);

  /// No description provided for @moneyOriginalAt.
  ///
  /// In en, this message translates to:
  /// **'{amount} at 1 {currency} = {rate} {base}'**
  String moneyOriginalAt(
    String amount,
    String rate,
    String base,
    String currency,
  );

  /// No description provided for @moneyFieldAccounts.
  ///
  /// In en, this message translates to:
  /// **'Accounts'**
  String get moneyFieldAccounts;

  /// No description provided for @moneyFieldAccount.
  ///
  /// In en, this message translates to:
  /// **'Account'**
  String get moneyFieldAccount;

  /// No description provided for @moneyFieldCategory.
  ///
  /// In en, this message translates to:
  /// **'Category'**
  String get moneyFieldCategory;

  /// No description provided for @moneyFieldDate.
  ///
  /// In en, this message translates to:
  /// **'Date'**
  String get moneyFieldDate;

  /// No description provided for @moneyFieldNote.
  ///
  /// In en, this message translates to:
  /// **'Note'**
  String get moneyFieldNote;

  /// No description provided for @moneyOpenStatement.
  ///
  /// In en, this message translates to:
  /// **'Open {account}'**
  String moneyOpenStatement(String account);

  /// No description provided for @moneyThisMonth.
  ///
  /// In en, this message translates to:
  /// **'{amount} this month'**
  String moneyThisMonth(String amount);

  /// No description provided for @moneyGroupEveryday.
  ///
  /// In en, this message translates to:
  /// **'Everyday'**
  String get moneyGroupEveryday;

  /// No description provided for @moneyGroupSavings.
  ///
  /// In en, this message translates to:
  /// **'Savings & investment'**
  String get moneyGroupSavings;

  /// No description provided for @moneyGroupOther.
  ///
  /// In en, this message translates to:
  /// **'Other'**
  String get moneyGroupOther;

  /// No description provided for @moneyRecent.
  ///
  /// In en, this message translates to:
  /// **'Recent'**
  String get moneyRecent;

  /// No description provided for @moneySearch.
  ///
  /// In en, this message translates to:
  /// **'Search notes and categories'**
  String get moneySearch;

  /// No description provided for @moneyNoMatchTitle.
  ///
  /// In en, this message translates to:
  /// **'No transactions here'**
  String get moneyNoMatchTitle;

  /// No description provided for @moneyNoMatchBody.
  ///
  /// In en, this message translates to:
  /// **'Try other filters.'**
  String get moneyNoMatchBody;

  /// No description provided for @moneyKindIn.
  ///
  /// In en, this message translates to:
  /// **'In'**
  String get moneyKindIn;

  /// No description provided for @moneyKindOut.
  ///
  /// In en, this message translates to:
  /// **'Out'**
  String get moneyKindOut;

  /// No description provided for @moneyKindTransfers.
  ///
  /// In en, this message translates to:
  /// **'Transfers'**
  String get moneyKindTransfers;

  /// No description provided for @moneyFilters.
  ///
  /// In en, this message translates to:
  /// **'Filters'**
  String get moneyFilters;

  /// No description provided for @moneyFiltersCount.
  ///
  /// In en, this message translates to:
  /// **'Filters · {count}'**
  String moneyFiltersCount(int count);

  /// No description provided for @moneyClearFilters.
  ///
  /// In en, this message translates to:
  /// **'Clear'**
  String get moneyClearFilters;

  /// No description provided for @moneyWhen.
  ///
  /// In en, this message translates to:
  /// **'When'**
  String get moneyWhen;

  /// No description provided for @moneyType.
  ///
  /// In en, this message translates to:
  /// **'Type'**
  String get moneyType;

  /// No description provided for @moneyShowCount.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =0{No transactions} =1{Show 1 transaction} other{Show {count} transactions}}'**
  String moneyShowCount(int count);

  /// No description provided for @moneyIn.
  ///
  /// In en, this message translates to:
  /// **'In {amount}'**
  String moneyIn(String amount);

  /// No description provided for @moneyOut.
  ///
  /// In en, this message translates to:
  /// **'Out {amount}'**
  String moneyOut(String amount);

  /// No description provided for @plannerViewsTooltip.
  ///
  /// In en, this message translates to:
  /// **'Day, week or month'**
  String get plannerViewsTooltip;

  /// No description provided for @plannerTabTasks.
  ///
  /// In en, this message translates to:
  /// **'Tasks'**
  String get plannerTabTasks;

  /// No description provided for @plannerTabGoals.
  ///
  /// In en, this message translates to:
  /// **'Goals'**
  String get plannerTabGoals;

  /// No description provided for @plannerDoneOf.
  ///
  /// In en, this message translates to:
  /// **'{done} of {total} done'**
  String plannerDoneOf(int done, int total);

  /// No description provided for @quickAddEndTime.
  ///
  /// In en, this message translates to:
  /// **'End time (optional)'**
  String get quickAddEndTime;

  /// No description provided for @quickAddRepeatNone.
  ///
  /// In en, this message translates to:
  /// **'Doesn\'t repeat'**
  String get quickAddRepeatNone;

  /// No description provided for @quickAddRepeatDaily.
  ///
  /// In en, this message translates to:
  /// **'Every day'**
  String get quickAddRepeatDaily;

  /// No description provided for @quickAddRepeatWeekly.
  ///
  /// In en, this message translates to:
  /// **'Every week'**
  String get quickAddRepeatWeekly;

  /// No description provided for @quickAddRepeatMonthly.
  ///
  /// In en, this message translates to:
  /// **'Every month'**
  String get quickAddRepeatMonthly;

  /// No description provided for @quickAddRepeat.
  ///
  /// In en, this message translates to:
  /// **'Repeat'**
  String get quickAddRepeat;

  /// No description provided for @quickAddNoGoal.
  ///
  /// In en, this message translates to:
  /// **'No goal'**
  String get quickAddNoGoal;

  /// No description provided for @quickAddGoal.
  ///
  /// In en, this message translates to:
  /// **'Goal'**
  String get quickAddGoal;

  /// No description provided for @quickAddTime.
  ///
  /// In en, this message translates to:
  /// **'Time'**
  String get quickAddTime;

  /// No description provided for @quickAddHint.
  ///
  /// In en, this message translates to:
  /// **'New task'**
  String get quickAddHint;

  /// No description provided for @quickAddAnother.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =1{Added · next task} other{{count} added · next task}}'**
  String quickAddAnother(int count);

  /// No description provided for @quickAddMore.
  ///
  /// In en, this message translates to:
  /// **'More options'**
  String get quickAddMore;

  /// No description provided for @quickAddAdd.
  ///
  /// In en, this message translates to:
  /// **'Add'**
  String get quickAddAdd;

  /// No description provided for @goalSourceManual.
  ///
  /// In en, this message translates to:
  /// **'Manual'**
  String get goalSourceManual;

  /// No description provided for @goalLast.
  ///
  /// In en, this message translates to:
  /// **'last {when}'**
  String goalLast(String when);

  /// No description provided for @goalUpdated.
  ///
  /// In en, this message translates to:
  /// **'updated {when}'**
  String goalUpdated(String when);

  /// No description provided for @goalToday.
  ///
  /// In en, this message translates to:
  /// **'today'**
  String get goalToday;

  /// No description provided for @goalYesterday.
  ///
  /// In en, this message translates to:
  /// **'yesterday'**
  String get goalYesterday;

  /// No description provided for @goalSourceExerciseBest.
  ///
  /// In en, this message translates to:
  /// **'Auto · best {exercise} set'**
  String goalSourceExerciseBest(String exercise);

  /// No description provided for @goalSourceExerciseDistance.
  ///
  /// In en, this message translates to:
  /// **'Auto · longest {exercise}'**
  String goalSourceExerciseDistance(String exercise);

  /// No description provided for @goalSourceWorkouts.
  ///
  /// In en, this message translates to:
  /// **'Auto · workouts done'**
  String get goalSourceWorkouts;

  /// No description provided for @goalSourceBodyWeight.
  ///
  /// In en, this message translates to:
  /// **'Auto · body weight'**
  String get goalSourceBodyWeight;

  /// No description provided for @goalSourceAccount.
  ///
  /// In en, this message translates to:
  /// **'Auto · {account} balance'**
  String goalSourceAccount(String account);

  /// No description provided for @goalSourceProtein.
  ///
  /// In en, this message translates to:
  /// **'Auto · protein, 7-day average'**
  String get goalSourceProtein;

  /// No description provided for @goalSourceTasks.
  ///
  /// In en, this message translates to:
  /// **'Auto · linked tasks done'**
  String get goalSourceTasks;

  /// No description provided for @goalBy.
  ///
  /// In en, this message translates to:
  /// **'by {date}'**
  String goalBy(String date);

  /// No description provided for @goalTasksDone.
  ///
  /// In en, this message translates to:
  /// **'{done} of {total} tasks done'**
  String goalTasksDone(int done, int total);

  /// No description provided for @goalNext.
  ///
  /// In en, this message translates to:
  /// **'next: {task}'**
  String goalNext(String task);

  /// No description provided for @goalOf.
  ///
  /// In en, this message translates to:
  /// **'of {target}'**
  String goalOf(String target);

  /// No description provided for @goalRecord.
  ///
  /// In en, this message translates to:
  /// **'Record'**
  String get goalRecord;

  /// No description provided for @goalTabTasks.
  ///
  /// In en, this message translates to:
  /// **'Tasks · {count}'**
  String goalTabTasks(int count);

  /// No description provided for @goalTrackTitle.
  ///
  /// In en, this message translates to:
  /// **'Track progress from'**
  String get goalTrackTitle;

  /// No description provided for @goalTrackLabel.
  ///
  /// In en, this message translates to:
  /// **'Track progress'**
  String get goalTrackLabel;

  /// No description provided for @goalTrackManualHint.
  ///
  /// In en, this message translates to:
  /// **'You record each value'**
  String get goalTrackManualHint;

  /// No description provided for @goalTrackPickExercise.
  ///
  /// In en, this message translates to:
  /// **'Which exercise?'**
  String get goalTrackPickExercise;

  /// No description provided for @goalTrackExerciseBest.
  ///
  /// In en, this message translates to:
  /// **'Best set'**
  String get goalTrackExerciseBest;

  /// No description provided for @goalTrackExerciseBestHint.
  ///
  /// In en, this message translates to:
  /// **'Heaviest weight lifted in an exercise'**
  String get goalTrackExerciseBestHint;

  /// No description provided for @goalTrackExerciseDistance.
  ///
  /// In en, this message translates to:
  /// **'Longest distance'**
  String get goalTrackExerciseDistance;

  /// No description provided for @goalTrackExerciseDistanceHint.
  ///
  /// In en, this message translates to:
  /// **'Longest run, ride or swim of an exercise'**
  String get goalTrackExerciseDistanceHint;

  /// No description provided for @goalTrackWorkouts.
  ///
  /// In en, this message translates to:
  /// **'Workouts done'**
  String get goalTrackWorkouts;

  /// No description provided for @goalTrackWorkoutsHint.
  ///
  /// In en, this message translates to:
  /// **'Finished workouts since the goal started'**
  String get goalTrackWorkoutsHint;

  /// No description provided for @goalTrackBodyWeight.
  ///
  /// In en, this message translates to:
  /// **'Body weight'**
  String get goalTrackBodyWeight;

  /// No description provided for @goalTrackBodyWeightHint.
  ///
  /// In en, this message translates to:
  /// **'Your latest weigh-in'**
  String get goalTrackBodyWeightHint;

  /// No description provided for @goalTrackAccount.
  ///
  /// In en, this message translates to:
  /// **'Account balance'**
  String get goalTrackAccount;

  /// No description provided for @goalTrackAccountHint.
  ///
  /// In en, this message translates to:
  /// **'Balance of one of your accounts'**
  String get goalTrackAccountHint;

  /// No description provided for @goalTrackProtein.
  ///
  /// In en, this message translates to:
  /// **'Protein'**
  String get goalTrackProtein;

  /// No description provided for @goalTrackProteinHint.
  ///
  /// In en, this message translates to:
  /// **'Average daily protein over 7 days'**
  String get goalTrackProteinHint;

  /// No description provided for @goalTrackTasks.
  ///
  /// In en, this message translates to:
  /// **'Linked tasks'**
  String get goalTrackTasks;

  /// No description provided for @goalTrackTasksHint.
  ///
  /// In en, this message translates to:
  /// **'How many linked tasks are done'**
  String get goalTrackTasksHint;

  /// No description provided for @goalReminderReplyBody.
  ///
  /// In en, this message translates to:
  /// **'How much so far? Reply with the new value.'**
  String get goalReminderReplyBody;

  /// No description provided for @goalReminderReplyAction.
  ///
  /// In en, this message translates to:
  /// **'Record'**
  String get goalReminderReplyAction;

  /// No description provided for @goalReminderReplyHint.
  ///
  /// In en, this message translates to:
  /// **'New value'**
  String get goalReminderReplyHint;

  /// No description provided for @dashboardKcalLeftShort.
  ///
  /// In en, this message translates to:
  /// **'kcal left'**
  String get dashboardKcalLeftShort;

  /// No description provided for @dashboardKcalOverShort.
  ///
  /// In en, this message translates to:
  /// **'kcal over'**
  String get dashboardKcalOverShort;

  /// No description provided for @dashboardPlannedOn.
  ///
  /// In en, this message translates to:
  /// **'Planned · {date}'**
  String dashboardPlannedOn(String date);

  /// No description provided for @dashboardNowUntil.
  ///
  /// In en, this message translates to:
  /// **'Now · until {time}'**
  String dashboardNowUntil(String time);

  /// No description provided for @dashboardNextAt.
  ///
  /// In en, this message translates to:
  /// **'Next · {time}'**
  String dashboardNextAt(String time);

  /// No description provided for @dashboardNextUp.
  ///
  /// In en, this message translates to:
  /// **'Next'**
  String get dashboardNextUp;

  /// No description provided for @dashboardAllDoneToday.
  ///
  /// In en, this message translates to:
  /// **'All done for today'**
  String get dashboardAllDoneToday;

  /// No description provided for @dashboardGoalBehind.
  ///
  /// In en, this message translates to:
  /// **'Behind pace: needs {amount} a week'**
  String dashboardGoalBehind(String amount);

  /// No description provided for @dashboardGoalOnPace.
  ///
  /// In en, this message translates to:
  /// **'On pace'**
  String get dashboardGoalOnPace;

  /// No description provided for @dashboardGoalBy.
  ///
  /// In en, this message translates to:
  /// **'by {date}'**
  String dashboardGoalBy(String date);

  /// No description provided for @dashboardOfIncome.
  ///
  /// In en, this message translates to:
  /// **'of {amount} in'**
  String dashboardOfIncome(String amount);

  /// No description provided for @dashboardAmountLeft.
  ///
  /// In en, this message translates to:
  /// **'{amount} left'**
  String dashboardAmountLeft(String amount);

  /// No description provided for @dashboardAmountOver.
  ///
  /// In en, this message translates to:
  /// **'{amount} over'**
  String dashboardAmountOver(String amount);

  /// No description provided for @dashboardDaysLeftInMonth.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =1{1 day left} other{{count} days left}}'**
  String dashboardDaysLeftInMonth(int count);

  /// No description provided for @settingsPaletteCustom.
  ///
  /// In en, this message translates to:
  /// **'Custom'**
  String get settingsPaletteCustom;

  /// No description provided for @settingsPaletteEditCustom.
  ///
  /// In en, this message translates to:
  /// **'Edit custom palette'**
  String get settingsPaletteEditCustom;

  /// No description provided for @customPaletteTitleDark.
  ///
  /// In en, this message translates to:
  /// **'Custom dark palette'**
  String get customPaletteTitleDark;

  /// No description provided for @customPaletteTitleLight.
  ///
  /// In en, this message translates to:
  /// **'Custom light palette'**
  String get customPaletteTitleLight;

  /// No description provided for @customPaletteHint.
  ///
  /// In en, this message translates to:
  /// **'Base16 colors. Each one says what it colors; type a hex value to change it.'**
  String get customPaletteHint;

  /// No description provided for @customPaletteInUse.
  ///
  /// In en, this message translates to:
  /// **'In use'**
  String get customPaletteInUse;

  /// No description provided for @customPaletteUse.
  ///
  /// In en, this message translates to:
  /// **'Use this palette'**
  String get customPaletteUse;

  /// No description provided for @customPalettePaste.
  ///
  /// In en, this message translates to:
  /// **'Paste base16 colors'**
  String get customPalettePaste;

  /// No description provided for @customPaletteReset.
  ///
  /// In en, this message translates to:
  /// **'Reset to defaults'**
  String get customPaletteReset;

  /// No description provided for @customPalettePasted.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =1{1 color pasted} other{{count} colors pasted}}'**
  String customPalettePasted(int count);

  /// No description provided for @customPalettePasteNone.
  ///
  /// In en, this message translates to:
  /// **'No base16 colors in the clipboard'**
  String get customPalettePasteNone;

  /// No description provided for @paletteRoleBackground.
  ///
  /// In en, this message translates to:
  /// **'background'**
  String get paletteRoleBackground;

  /// No description provided for @paletteRoleCards.
  ///
  /// In en, this message translates to:
  /// **'cards'**
  String get paletteRoleCards;

  /// No description provided for @paletteRoleChips.
  ///
  /// In en, this message translates to:
  /// **'chips and tracks'**
  String get paletteRoleChips;

  /// No description provided for @paletteRoleSheets.
  ///
  /// In en, this message translates to:
  /// **'sheets and menus'**
  String get paletteRoleSheets;

  /// No description provided for @paletteRoleText.
  ///
  /// In en, this message translates to:
  /// **'text'**
  String get paletteRoleText;

  /// No description provided for @paletteRoleSecondaryText.
  ///
  /// In en, this message translates to:
  /// **'secondary text'**
  String get paletteRoleSecondaryText;

  /// No description provided for @paletteRoleLines.
  ///
  /// In en, this message translates to:
  /// **'lines'**
  String get paletteRoleLines;

  /// No description provided for @paletteRoleAccent.
  ///
  /// In en, this message translates to:
  /// **'accent'**
  String get paletteRoleAccent;

  /// No description provided for @paletteRoleTextOnColor.
  ///
  /// In en, this message translates to:
  /// **'text on colored buttons'**
  String get paletteRoleTextOnColor;

  /// No description provided for @paletteRoleSuccess.
  ///
  /// In en, this message translates to:
  /// **'success'**
  String get paletteRoleSuccess;

  /// No description provided for @paletteRoleWarning.
  ///
  /// In en, this message translates to:
  /// **'warning'**
  String get paletteRoleWarning;

  /// No description provided for @paletteRoleDanger.
  ///
  /// In en, this message translates to:
  /// **'danger'**
  String get paletteRoleDanger;

  /// No description provided for @paletteRoleUnused.
  ///
  /// In en, this message translates to:
  /// **'Not used yet'**
  String get paletteRoleUnused;
}

class _AppLocalizationsDelegate
    extends LocalizationsDelegate<AppLocalizations> {
  const _AppLocalizationsDelegate();

  @override
  Future<AppLocalizations> load(Locale locale) {
    return SynchronousFuture<AppLocalizations>(lookupAppLocalizations(locale));
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'es', 'fr'].contains(locale.languageCode);

  @override
  bool shouldReload(_AppLocalizationsDelegate old) => false;
}

AppLocalizations lookupAppLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return AppLocalizationsEn();
    case 'es':
      return AppLocalizationsEs();
    case 'fr':
      return AppLocalizationsFr();
  }

  throw FlutterError(
    'AppLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
