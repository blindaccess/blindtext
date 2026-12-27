//! reader commands and parameters of the structural navigator.

/// direction of traversal within a structure.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum NavigationDirection {
    Previous,
    Next,
}

/// type of object that accepts structural navigation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum StructuralElement {
    Quote,
    ControlButton,
    CheckboxOfVerification,
    FrameCombined,
    FieldOfText,
    FieldOfForm,
    Title,
    AccessibleImage,
    PointOfReference,
    List,
    ElementOfList,
    Paragraph,
    ButtonOfOption,
    Grid,
    Link,
    LinkNoVisited,
    LinkVisited,
    ObjectLarge,
    ElementClicable,
    FrameInternal,
    Annotation,
    Equation,
}

/// heading level used by the structural navigation commands.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum HeadingLevel {
    One,
    Two,
    Three,
    Four,
    Five,
    Six,
}

/// movement requested within a live region.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum LiveRegionNavigation {
    Previous,
    Next,
    Last,
}

/// reader action invocable by keyboard or other control.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ReaderCommand {
    /// corresponde a f32.001; nombre heredado: `show_actions_list`.
    ShowTheListOfActionsOfObject,
    /// Reads the previous action of the open list.
    SelectPreviousObjectAction,
    /// Reads the next action of the open list.
    SelectNextObjectAction,
    /// Executes the selected action.
    ExecuteSelectedObjectAction,
    /// corresponde a f32.002; nombre heredado: `panBrailleLeftHandler`.
    ScrollTheLineBrailleTOTheLeft,
    /// corresponde a f32.003; nombre heredado: `panBrailleRightHandler`.
    ScrollTheLineBrailleTOTheRight,
    /// corresponde a f32.004; nombre heredado: `contractedBrailleHandler`.
    ToggleBrailleCollapsed,
    /// corresponde a f32.005; nombre heredado: `toggle_braille_monitor`.
    ToggleTheMonitorBraille,
    /// corresponde a f32.006; nombre heredado: `toggle_enabled`.
    ToggleTheNavigationWithCursor,
    /// corresponde a f32.007; nombre heredado: `next_character`.
    GoToTheCharacterNext,
    /// corresponde a f32.008; nombre heredado: `previous_character`.
    GoToTheCharacterPrevious,
    /// corresponde a f32.009; nombre heredado: `next_word`.
    GoTOTheWordNext,
    /// corresponde a f32.010; nombre heredado: `previous_word`.
    GoTOTheWordPrevious,
    /// corresponde a f32.011; nombre heredado: `next_line`.
    GoTOTheLineNext,
    /// corresponde a f32.012; nombre heredado: `previous_line`.
    GoTOTheLinePrevious,
    /// corresponde a f32.013; nombre heredado: `start_of_file`.
    GoToTheStartOfDocument,
    /// corresponde a f32.014; nombre heredado: `end_of_file`.
    GoToTheFinalOfDocument,
    /// corresponde a f32.015; nombre heredado: `start_of_line`.
    GoToTheStartOfTheLine,
    /// corresponde a f32.016; nombre heredado: `end_of_line`.
    GoToTheFinalOfTheLine,
    /// corresponde a f32.017; nombre heredado: `toggle_layout_mode`.
    ToggleTheModeOfDesign,
    /// corresponde a f32.018; nombre heredado: `select_next_character`.
    SelectTheCharacterNext,
    /// corresponde a f32.019; nombre heredado: `select_previous_character`.
    SelectTheCharacterPrevious,
    /// corresponde a f32.020; nombre heredado: `select_next_word`.
    SelectTheWordNext,
    /// corresponde a f32.021; nombre heredado: `select_previous_word`.
    SelectTheWordPrevious,
    /// corresponde a f32.022; nombre heredado: `select_next_line`.
    SelectTheLineNext,
    /// corresponde a f32.023; nombre heredado: `select_previous_line`.
    SelectTheLinePrevious,
    /// corresponde a f32.024; nombre heredado: `select_start_of_file`.
    SelectUntilTheStartOfDocument,
    /// corresponde a f32.025; nombre heredado: `select_end_of_file`.
    SelectUntilTheFinalOfDocument,
    /// corresponde a f32.026; nombre heredado: `select_start_of_line`.
    SelectUntilTheStartOfTheLine,
    /// corresponde a f32.027; nombre heredado: `select_end_of_line`.
    SelectUntilTheFinalOfTheLine,
    /// corresponde a f32.028; nombre heredado: `chat_toggle_room_name_prefix`.
    ToggleTheNameOfRoomBeforeOfEachMessage,
    /// corresponde a f32.029; nombre heredado: `chat_toggle_buddy_typing`.
    ToggleTheNoticeOfThatSomeoneWrites,
    /// corresponde a f32.030; nombre heredado: `chat_toggle_message_histories`.
    ToggleHistoriesPerRoom,
    /// corresponde a f32.031; nombre heredado: `chat_previous_message`.
    ReadTheMessageOfChatPrevious,
    /// corresponde a f32.032; nombre heredado: `chat_next_message`.
    ReadTheMessageOfChatNext,
    /// corresponde a f32.033; nombre heredado: `present_clipboard_contents`.
    ReadTheContentOfClipboard,
    /// corresponde a f32.034; nombre heredado: `toggle_keyboard_layout`.
    ToggleDistributionOfDesktopANDOfLaptop,
    /// corresponde a f32.035; nombre heredado: `cycleDebugLevelHandler`.
    ChangeTheLevelOfDebugging,
    /// corresponde a f32.036; nombre heredado: `clear_atspi_app_cache`.
    EmptyTheCacheOfTheApplication,
    /// corresponde a f32.037; nombre heredado: `toggle_presentation_mode`.
    ToggleModeNavigationANDModeFocus,
    /// corresponde a f32.038; nombre heredado: `enable_sticky_focus_mode`.
    SetTheModeFocus,
    /// corresponde a f32.039; nombre heredado: `enable_sticky_browse_mode`.
    SetTheModeNavigation,
    /// corresponde a f32.040; nombre heredado: `findHandler`.
    OpenTheSearch,
    /// corresponde a f32.041; nombre heredado: `findNextHandler`.
    SearchNext,
    /// corresponde a f32.042; nombre heredado: `findPreviousHandler`.
    SearchPrevious,
    SearchReviewClipboard,
    SearchReviewNext,
    SearchReviewPrevious,
    /// corresponde a f32.043; nombre heredado: `toggleFlatReviewModeHandler`.
    ToggleTheReviewFlat,
    /// corresponde a f32.044; nombre heredado: `reviewHomeHandler`.
    GoUpTOTheLeft,
    /// corresponde a f32.045; nombre heredado: `reviewEndHandler`.
    GoDownTOTheRight,
    /// corresponde a f32.046; nombre heredado: `reviewBottomLeftHandler`.
    GoDownTOTheLeft,
    /// corresponde a f32.047; nombre heredado: `reviewPreviousLineHandler`.
    LinePrevious,
    /// corresponde a f32.048; nombre heredado: `reviewCurrentLineHandler`.
    ReadLineCurrent,
    /// corresponde a f32.049; nombre heredado: `reviewNextLineHandler`.
    LineNext,
    /// corresponde a f32.050; nombre heredado: `reviewSpellCurrentLineHandler`.
    SpellTheLine,
    /// corresponde a f32.051; nombre heredado: `reviewPhoneticCurrentLineHandler`.
    SpellTheLineWithAlphabetPhonetic,
    /// corresponde a f32.052; nombre heredado: `reviewEndOfLineHandler`.
    GoToTheFinalOfTheLineOfReview,
    /// corresponde a f32.053; nombre heredado: `reviewPreviousItemHandler`.
    WordPrevious,
    /// corresponde a f32.054; nombre heredado: `reviewCurrentItemHandler`.
    ReadWordCurrent,
    /// corresponde a f32.055; nombre heredado: `reviewNextItemHandler`.
    WordNext,
    /// corresponde a f32.056; nombre heredado: `reviewSpellCurrentItemHandler`.
    SpellTheWord,
    /// corresponde a f32.057; nombre heredado: `reviewPhoneticCurrentItemHandler`.
    SpellTheWordWithAlphabetPhonetic,
    /// corresponde a f32.058; nombre heredado: `reviewPreviousCharacterHandler`.
    CharacterPrevious,
    /// corresponde a f32.059; nombre heredado: `reviewCurrentCharacterHandler`.
    ReadCharacterCurrent,
    /// corresponde a f32.060; nombre heredado: `reviewSpellCurrentCharacterHandler`.
    ReadTheCharacterWithAlphabetPhonetic,
    /// corresponde a f32.061; nombre heredado: `reviewUnicodeCurrentCharacterHandler`.
    SayTheValueUnicodeOfCharacter,
    /// corresponde a f32.062; nombre heredado: `reviewNextCharacterHandler`.
    CharacterNext,
    /// corresponde a f32.063; nombre heredado: `reviewCurrentAccessibleHandler`.
    ReadTheObjectCurrent,
    /// corresponde a f32.064; nombre heredado: `reviewAboveHandler`.
    ObjectOfUp,
    /// corresponde a f32.065; nombre heredado: `reviewBelowHandler`.
    ObjectOfDown,
    /// corresponde a f32.066; nombre heredado: `showContentsHandler`.
    ShowTheContentComplete,
    /// corresponde a f32.067; nombre heredado: `flatReviewCopyHandler`.
    CopyItReviewed,
    /// corresponde a f32.068; nombre heredado: `flatReviewAppendHandler`.
    AppendItReviewedToTheClipboard,
    /// corresponde a f32.069; nombre heredado: `flatReviewSayAllHandler`.
    SayAllFromThePosition,
    /// corresponde a f32.070; nombre heredado: `flatReviewToggleRestrictHandler`.
    LimitToTheObjectCurrent,
    /// corresponde a f32.071; nombre heredado: `move_review_to_focus`.
    CarryTheReviewToTheFocus,
    /// corresponde a f32.072; nombre heredado: `move_focus_to_review`.
    CarryTheFocusTOTheReview,
    /// corresponde a f32.073; nombre heredado: `enterLearnModeHandler`.
    EnterToTheModeLearning,
    /// corresponde a f32.074; nombre heredado: `toggle_live_region_support`.
    ToggleRegionsLive,
    /// corresponde a f32.075; nombre heredado: `present_previous_live_region_message`.
    ReadTheMessageLivePrevious,
    /// corresponde a f32.076; nombre heredado: `advance_live_politeness`.
    ChangeTheCourtesyOfTheRegionCurrent,
    /// corresponde a f32.077; nombre heredado: `toggle_live_region_presentation`.
    SilenceRegionsLive,
    /// corresponde a f32.078; nombre heredado: `present_next_live_region_message`.
    ReadTheMessageLiveNext,
    /// corresponde a f32.079; nombre heredado: `math_enter`.
    EnterTOTheNavigationMathematics,
    /// corresponde a f32.080; nombre heredado: `toggleMouseReviewHandler`.
    ToggleReviewWithMouse,
    /// corresponde a f32.081; nombre heredado: `routePointerToItemHandler`.
    CarryThePointerToTheObjectCurrent,
    /// corresponde a f32.082; nombre heredado: `leftClickReviewItemHandler`.
    ClickLeftInTheObjectCurrent,
    /// corresponde a f32.083; nombre heredado: `rightClickReviewItemHandler`.
    ClickRightInTheObjectCurrent,
    /// corresponde a f32.084; nombre heredado: `present_last_notification`.
    ReadTheLastNotification,
    /// corresponde a f32.085; nombre heredado: `present_next_notification`.
    ReadTheNotificationNext,
    /// corresponde a f32.086; nombre heredado: `present_previous_notification`.
    ReadTheNotificationPrevious,
    /// corresponde a f32.087; nombre heredado: `show_notification_list`.
    ShowTheListOfNotifications,
    /// corresponde a f32.088; nombre heredado: `object_navigator_up`.
    RaiseToTheParent,
    /// corresponde a f32.089; nombre heredado: `object_navigator_down`.
    LowerToTheFirstChild,
    /// corresponde a f32.090; nombre heredado: `object_navigator_next`.
    SiblingNext,
    /// corresponde a f32.091; nombre heredado: `object_navigator_previous`.
    SiblingPrevious,
    /// corresponde a f32.092; nombre heredado: `object_navigator_perform_action`.
    Activate,
    /// corresponde a f32.093; nombre heredado: `object_navigator_toggle_simplify`.
    ToggleTreeSimplified,
    /// corresponde a f32.094; nombre heredado: `cycleSettingsProfileHandler`.
    ChangeOfProfile,
    /// corresponde a f32.095; nombre heredado: `presentCurrentProfileHandler`.
    SayTheProfileCurrent,
    /// corresponde a f32.096; nombre heredado: `sayAllHandler`.
    SayAll,
    /// corresponds to f20.010: during «decir todo», jump to the next sentence.
    SayAllForward,
    /// corresponds to f20.010: during «decir todo», go back to the previous sentence.
    SayAllBackward,
    /// corresponde a f32.097; nombre heredado: `shutdownHandler`.
    ExitOfReader,
    /// corresponde a f32.098; nombre heredado: `preferencesSettingsHandler`.
    OpenPreferences,
    /// corresponde a f32.099; nombre heredado: `appPreferencesSettingsHandler`.
    OpenPreferencesOfTheApplication,
    /// corresponde a f32.100; nombre heredado: `cycleCapitalizationStyleHandler`.
    ChangeTheStyleOfUppercase,
    /// corresponde a f32.101; nombre heredado: `cycleSpeakingPunctuationLevelHandler`.
    ChangeTheLevelOfScore,
    /// corresponde a f32.102; nombre heredado: `cycleSynthesizerHandler`.
    ChangeOfEngineOfSpeech,
    /// corresponde a f32.103; nombre heredado: `cycleVoiceSetHandler`.
    ChangeOfSetOfVoices,
    /// corresponde a f32.104; nombre heredado: `toggleSilenceSpeechHandler`.
    SilenceTheSpeech,
    /// corresponde a f32.105; nombre heredado: `decreaseSpeechRateHandler`.
    LowerTheSpeed,
    /// corresponde a f32.106; nombre heredado: `increaseSpeechRateHandler`.
    RaiseTheSpeed,
    /// corresponde a f32.107; nombre heredado: `decreaseSpeechPitchHandler`.
    LowerTheTone,
    /// corresponde a f32.108; nombre heredado: `increaseSpeechPitchHandler`.
    RaiseTheTone,
    /// corresponde a f32.109; nombre heredado: `decreaseSpeechInflectionHandler`.
    LowerTheInflection,
    /// corresponde a f32.110; nombre heredado: `increaseSpeechInflectionHandler`.
    RaiseTheInflection,
    /// corresponde a f32.111; nombre heredado: `decreaseSpeechVolumeHandler`.
    LowerTheVolume,
    /// corresponde a f32.112; nombre heredado: `increaseSpeechVolumeHandler`.
    RaiseTheVolume,
    /// corresponde a f32.113; nombre heredado: `changeNumberStyleHandler`.
    ChangeTheReadingOfNumbers,
    /// corresponde a f32.114; nombre heredado: `toggleSpeechVerbosityHandler`.
    ToggleVerbosityBriefANDDetailed,
    /// corresponde a f32.115; nombre heredado: `toggleSpeakingIndentationHandler`.
    ToggleReadingOfIndentation,
    /// corresponde a f32.116; nombre heredado: `toggleTableCellReadModeHandler`.
    ToggleReadCellORRow,
    /// corresponde a f32.117; nombre heredado: `toggle_speech_monitor`.
    ToggleTheMonitorOfSpeech,
    /// corresponde a f32.118; nombre heredado: `cycle_text_attribute_change_mode`.
    ChangeAsAnnounceAttributesOfText,
    /// corresponde a f32.119; nombre heredado: `structural_navigator_mode_cycle`.
    ChangeTheModeOfNavigationStructural,
    /// corresponde a f32.120; nombre heredado: `presentTimeHandler`.
    SayTheTime,
    /// corresponde a f32.121; nombre heredado: `presentDateHandler`.
    SayTheDate,
    /// corresponde a f32.122; nombre heredado: `present_battery_status`.
    SayTheStateOfTheBattery,
    /// corresponde a f32.123; nombre heredado: `present_cpu_and_memory_usage`.
    SayUseOfCpuANDMemory,
    /// corresponde a f32.124; nombre heredado: `present_modifier_keys_state`.
    SayTheStateOfTheModifiers,
    /// corresponde a f32.125; nombre heredado: `table_navigator_toggle_enabled`.
    ToggleTheNavigationOfTables,
    ReadTableHeaders,
    SetColumnHeadersRow,
    SetRowHeadersColumn,
    /// corresponde a f32.126; nombre heredado: `table_cell_left`.
    CellOfTheLeft,
    /// corresponde a f32.127; nombre heredado: `table_cell_right`.
    CellOfTheRight,
    /// corresponde a f32.128; nombre heredado: `table_cell_up`.
    CellOfUp,
    /// corresponde a f32.129; nombre heredado: `table_cell_down`.
    CellOfDown,
    /// corresponde a f32.130; nombre heredado: `table_cell_first`.
    FirstCellOfTheTable,
    /// corresponde a f32.131; nombre heredado: `table_cell_last`.
    LastCellOfTheTable,
    /// corresponde a f32.132; nombre heredado: `table_cell_beginning_of_row`.
    StartOfTheRow,
    /// corresponde a f32.133; nombre heredado: `table_cell_end_of_row`.
    FinalOfTheRow,
    /// corresponde a f32.134; nombre heredado: `table_cell_top_of_column`.
    UpOfTheColumn,
    /// corresponde a f32.135; nombre heredado: `table_cell_bottom_of_column`.
    DownOfTheColumn,
    /// corresponde a f32.136; nombre heredado: `set_dynamic_column_headers_row`.
    SetRowOfHeaders,
    /// corresponde a f32.137; nombre heredado: `clear_dynamic_column_headers_row`.
    RemoveRowOfHeaders,
    /// corresponde a f32.138; nombre heredado: `set_dynamic_row_headers_column`.
    SetColumnOfHeaders,
    /// corresponde a f32.139; nombre heredado: `clear_dynamic_row_headers_column`.
    RemoveColumnOfHeaders,
    /// corresponde a f32.140; nombre heredado: `cycleKeyEchoHandler`.
    ChangeTheEchoOfKeys,
    /// corresponde a f32.141; nombre heredado: `readCharAttributesHandler`.
    ReadAttributesOfCharacter,
    /// corresponde a f32.142; nombre heredado: `show_character_attributes`.
    ShowAttributesOfCharacter,
    /// corresponde a f32.143; nombre heredado: `presentSizeAndPositionHandler`.
    SaySizeANDPosition,
    /// corresponde a f32.144; nombre heredado: `getTitleHandler`.
    ReadTheTitle,
    /// corresponde a f32.145; nombre heredado: `getStatusBarHandler`.
    ReadTheBarOfState,
    /// corresponde a f32.146; nombre heredado: `present_default_button`.
    ReadTheButtonPerDefault,
    /// corresponde a f32.147; nombre heredado: `present_cell_formula`.
    ReadTheFormulaOfTheCell,
    /// corresponde a f32.148; nombre heredado: `whereAmIBasicHandler`.
    WhereIAmBasic,
    /// corresponde a f32.149; nombre heredado: `whereAmIDetailedHandler`.
    WhereIAmDetailed,
    /// corresponde a f32.150; nombre heredado: `whereAmILinkHandler`.
    ReadTheLinkCurrent,
    /// corresponde a f32.151; nombre heredado: `whereAmISelectionHandler`.
    ReadTheSelectionCurrent,
    /// Send the next key to the focused application.
    PassNextKey,
    /// corresponds to f32.153; action of the legacy administrator for sleep mode.
    ToggleTheModeSleeping,

    /// The pairs f32.154 to f32.218 of structural navigation: a type and a direction.
    NavigateElementStructural {
        element: StructuralElement,
        direction_value: NavigationDirection,
    },
    /// corresponde a f32.156, f32.159, f32.162, f32.165, f32.168, f32.171, f32.174, f32.177, f32.180, f32.183, f32.186, f32.189, f32.192, f32.195, f32.198, f32.201, f32.204, f32.207, f32.210, f32.213, f32.216 y f32.219.
    ShowListStructural(StructuralElement),
    /// corresponde a f32.220.
    NavigateSeparator(NavigationDirection),
    /// corresponde a f32.221; agrupa los nombres heredados `previous_live_region`, `next_live_region` y `last_live_region`.
    MovePerRegionsLive(LiveRegionNavigation),
    /// corresponds to f32.222–f32.227; the level selects one of the six legacy commands per level.
    NavigateTitlePerLevel {
        tier: HeadingLevel,
        direction_value: NavigationDirection,
    },
    /// corresponde a f32.222–f32.227.
    ShowListOfTitlesPerLevel(HeadingLevel),
}
