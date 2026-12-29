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
    ClickableElement,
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
    /// corresponds to f32.001; inherited name: `show_actions_list`.
    ShowTheListOfActionsOfObject,
    /// Reads the previous action of the open list.
    SelectPreviousObjectAction,
    /// Reads the next action of the open list.
    SelectNextObjectAction,
    /// Executes the selected action.
    ExecuteSelectedObjectAction,
    /// corresponds to f32.002; inherited name: `panBrailleLeftHandler`.
    ScrollTheLineBrailleTOTheLeft,
    /// corresponds to f32.003; inherited name: `panBrailleRightHandler`.
    ScrollTheLineBrailleTOTheRight,
    /// corresponds to f32.004; inherited name: `contractedBrailleHandler`.
    ToggleBrailleCollapsed,
    /// corresponds to f32.005; inherited name: `toggle_braille_monitor`.
    ToggleTheMonitorBraille,
    /// corresponds to f32.006; inherited name: `toggle_enabled`.
    ToggleTheNavigationWithCursor,
    /// corresponds to f32.007; inherited name: `next_character`.
    GoToTheCharacterNext,
    /// corresponds to f32.008; inherited name: `previous_character`.
    GoToTheCharacterPrevious,
    /// corresponds to f32.009; inherited name: `next_word`.
    GoTOTheWordNext,
    /// corresponds to f32.010; inherited name: `previous_word`.
    GoTOTheWordPrevious,
    /// corresponds to f32.011; inherited name: `next_line`.
    GoTOTheLineNext,
    /// corresponds to f32.012; inherited name: `previous_line`.
    GoTOTheLinePrevious,
    /// corresponds to f32.013; inherited name: `start_of_file`.
    GoToTheStartOfDocument,
    /// corresponds to f32.014; inherited name: `end_of_file`.
    GoToTheFinalOfDocument,
    /// corresponds to f32.015; inherited name: `start_of_line`.
    GoToTheStartOfTheLine,
    /// corresponds to f32.016; inherited name: `end_of_line`.
    GoToTheFinalOfTheLine,
    /// corresponds to f32.017; inherited name: `toggle_layout_mode`.
    ToggleTheModeOfDesign,
    /// corresponds to f32.018; inherited name: `select_next_character`.
    SelectTheCharacterNext,
    /// corresponds to f32.019; inherited name: `select_previous_character`.
    SelectTheCharacterPrevious,
    /// corresponds to f32.020; inherited name: `select_next_word`.
    SelectTheWordNext,
    /// corresponds to f32.021; inherited name: `select_previous_word`.
    SelectTheWordPrevious,
    /// corresponds to f32.022; inherited name: `select_next_line`.
    SelectTheLineNext,
    /// corresponds to f32.023; inherited name: `select_previous_line`.
    SelectTheLinePrevious,
    /// corresponds to f32.024; inherited name: `select_start_of_file`.
    SelectUntilTheStartOfDocument,
    /// corresponds to f32.025; inherited name: `select_end_of_file`.
    SelectUntilTheFinalOfDocument,
    /// corresponds to f32.026; inherited name: `select_start_of_line`.
    SelectUntilTheStartOfTheLine,
    /// corresponds to f32.027; inherited name: `select_end_of_line`.
    SelectUntilTheFinalOfTheLine,
    /// corresponds to f32.028; inherited name: `chat_toggle_room_name_prefix`.
    ToggleTheNameOfRoomBeforeOfEachMessage,
    /// corresponds to f32.029; inherited name: `chat_toggle_buddy_typing`.
    ToggleTheNoticeOfThatSomeoneWrites,
    /// corresponds to f32.030; inherited name: `chat_toggle_message_histories`.
    ToggleHistoriesPerRoom,
    /// corresponds to f32.031; inherited name: `chat_previous_message`.
    ReadTheMessageOfChatPrevious,
    /// corresponds to f32.032; inherited name: `chat_next_message`.
    ReadTheMessageOfChatNext,
    /// corresponds to f32.033; inherited name: `present_clipboard_contents`.
    ReadTheContentOfClipboard,
    /// corresponds to f32.034; inherited name: `toggle_keyboard_layout`.
    ToggleDistributionOfDesktopANDOfLaptop,
    /// corresponds to f32.035; inherited name: `cycleDebugLevelHandler`.
    ChangeTheLevelOfDebugging,
    /// corresponds to f32.036; inherited name: `clear_atspi_app_cache`.
    EmptyTheCacheOfTheApplication,
    /// corresponds to f32.037; inherited name: `toggle_presentation_mode`.
    ToggleModeNavigationANDModeFocus,
    /// corresponds to f32.038; inherited name: `enable_sticky_focus_mode`.
    SetTheModeFocus,
    /// corresponds to f32.039; inherited name: `enable_sticky_browse_mode`.
    SetTheModeNavigation,
    /// corresponds to f32.040; inherited name: `findHandler`.
    OpenTheSearch,
    /// corresponds to f32.041; inherited name: `findNextHandler`.
    SearchNext,
    /// corresponds to f32.042; inherited name: `findPreviousHandler`.
    SearchPrevious,
    SearchReviewClipboard,
    SearchReviewNext,
    SearchReviewPrevious,
    /// corresponds to f32.043; inherited name: `toggleFlatReviewModeHandler`.
    ToggleTheReviewFlat,
    /// corresponds to f32.044; inherited name: `reviewHomeHandler`.
    GoUpTOTheLeft,
    /// corresponds to f32.045; inherited name: `reviewEndHandler`.
    GoDownTOTheRight,
    /// corresponds to f32.046; inherited name: `reviewBottomLeftHandler`.
    GoDownTOTheLeft,
    /// corresponds to f32.047; inherited name: `reviewPreviousLineHandler`.
    LinePrevious,
    /// corresponds to f32.048; inherited name: `reviewCurrentLineHandler`.
    ReadLineCurrent,
    /// corresponds to f32.049; inherited name: `reviewNextLineHandler`.
    LineNext,
    /// corresponds to f32.050; inherited name: `reviewSpellCurrentLineHandler`.
    SpellTheLine,
    /// corresponds to f32.051; inherited name: `reviewPhoneticCurrentLineHandler`.
    SpellTheLineWithAlphabetPhonetic,
    /// corresponds to f32.052; inherited name: `reviewEndOfLineHandler`.
    GoToTheFinalOfTheLineOfReview,
    /// corresponds to f32.053; inherited name: `reviewPreviousItemHandler`.
    WordPrevious,
    /// corresponds to f32.054; inherited name: `reviewCurrentItemHandler`.
    ReadWordCurrent,
    /// corresponds to f32.055; inherited name: `reviewNextItemHandler`.
    WordNext,
    /// corresponds to f32.056; inherited name: `reviewSpellCurrentItemHandler`.
    SpellTheWord,
    /// corresponds to f32.057; inherited name: `reviewPhoneticCurrentItemHandler`.
    SpellTheWordWithAlphabetPhonetic,
    /// corresponds to f32.058; inherited name: `reviewPreviousCharacterHandler`.
    CharacterPrevious,
    /// corresponds to f32.059; inherited name: `reviewCurrentCharacterHandler`.
    ReadCharacterCurrent,
    /// corresponds to f32.060; inherited name: `reviewSpellCurrentCharacterHandler`.
    ReadTheCharacterWithAlphabetPhonetic,
    /// corresponds to f32.061; inherited name: `reviewUnicodeCurrentCharacterHandler`.
    SayTheValueUnicodeOfCharacter,
    /// corresponds to f32.062; inherited name: `reviewNextCharacterHandler`.
    CharacterNext,
    /// corresponds to f32.063; inherited name: `reviewCurrentAccessibleHandler`.
    ReadTheObjectCurrent,
    /// corresponds to f32.064; inherited name: `reviewAboveHandler`.
    ObjectOfUp,
    /// corresponds to f32.065; inherited name: `reviewBelowHandler`.
    ObjectOfDown,
    /// corresponds to f32.066; inherited name: `showContentsHandler`.
    ShowTheContentComplete,
    /// corresponds to f32.067; inherited name: `flatReviewCopyHandler`.
    CopyItReviewed,
    /// corresponds to f32.068; inherited name: `flatReviewAppendHandler`.
    AppendItReviewedToTheClipboard,
    /// corresponds to f32.069; inherited name: `flatReviewSayAllHandler`.
    SayAllFromThePosition,
    /// corresponds to f32.070; inherited name: `flatReviewToggleRestrictHandler`.
    LimitToTheObjectCurrent,
    /// corresponds to f32.071; inherited name: `move_review_to_focus`.
    CarryTheReviewToTheFocus,
    /// corresponds to f32.072; inherited name: `move_focus_to_review`.
    CarryTheFocusTOTheReview,
    /// corresponds to f32.073; inherited name: `enterLearnModeHandler`.
    EnterToTheModeLearning,
    /// corresponds to f32.074; inherited name: `toggle_live_region_support`.
    ToggleRegionsLive,
    /// corresponds to f32.075; inherited name: `present_previous_live_region_message`.
    ReadTheMessageLivePrevious,
    /// corresponds to f32.076; inherited name: `advance_live_politeness`.
    ChangeTheCourtesyOfTheRegionCurrent,
    /// corresponds to f32.077; inherited name: `toggle_live_region_presentation`.
    SilenceRegionsLive,
    /// corresponds to f32.078; inherited name: `present_next_live_region_message`.
    ReadTheMessageLiveNext,
    /// corresponds to f32.079; inherited name: `math_enter`.
    EnterTOTheNavigationMathematics,
    /// corresponds to f32.080; inherited name: `toggleMouseReviewHandler`.
    ToggleReviewWithMouse,
    /// corresponds to f32.081; inherited name: `routePointerToItemHandler`.
    CarryThePointerToTheObjectCurrent,
    /// corresponds to f32.082; inherited name: `leftClickReviewItemHandler`.
    ClickLeftInTheObjectCurrent,
    /// corresponds to f32.083; inherited name: `rightClickReviewItemHandler`.
    ClickRightInTheObjectCurrent,
    /// corresponds to f32.084; inherited name: `present_last_notification`.
    ReadTheLastNotification,
    /// corresponds to f32.085; inherited name: `present_next_notification`.
    ReadTheNotificationNext,
    /// corresponds to f32.086; inherited name: `present_previous_notification`.
    ReadTheNotificationPrevious,
    /// corresponds to f32.087; inherited name: `show_notification_list`.
    ShowTheListOfNotifications,
    /// corresponds to f32.088; inherited name: `object_navigator_up`.
    RaiseToTheParent,
    /// corresponds to f32.089; inherited name: `object_navigator_down`.
    LowerToTheFirstChild,
    /// corresponds to f32.090; inherited name: `object_navigator_next`.
    SiblingNext,
    /// corresponds to f32.091; inherited name: `object_navigator_previous`.
    SiblingPrevious,
    /// corresponds to f32.092; inherited name: `object_navigator_perform_action`.
    Activate,
    /// corresponds to f32.093; inherited name: `object_navigator_toggle_simplify`.
    ToggleTreeSimplified,
    /// corresponds to f32.094; inherited name: `cycleSettingsProfileHandler`.
    ChangeOfProfile,
    /// corresponds to f32.095; inherited name: `presentCurrentProfileHandler`.
    SayTheProfileCurrent,
    /// corresponds to f32.096; inherited name: `sayAllHandler`.
    SayAll,
    /// corresponds to f20.010: during «decir todo», jump to the next sentence.
    SayAllForward,
    /// corresponds to f20.010: during «decir todo», go back to the previous sentence.
    SayAllBackward,
    /// corresponds to f32.097; inherited name: `shutdownHandler`.
    ExitOfReader,
    /// corresponds to f32.098; inherited name: `preferencesSettingsHandler`.
    OpenPreferences,
    /// corresponds to f32.099; inherited name: `appPreferencesSettingsHandler`.
    OpenPreferencesOfTheApplication,
    /// corresponds to f32.100; inherited name: `cycleCapitalizationStyleHandler`.
    ChangeTheStyleOfUppercase,
    /// corresponds to f32.101; inherited name: `cycleSpeakingPunctuationLevelHandler`.
    ChangeTheLevelOfScore,
    /// corresponds to f32.102; inherited name: `cycleSynthesizerHandler`.
    ChangeOfEngineOfSpeech,
    /// corresponds to f32.103; inherited name: `cycleVoiceSetHandler`.
    ChangeOfVoice,
    /// corresponds to f32.104; inherited name: `toggleSilenceSpeechHandler`.
    SilenceTheSpeech,
    /// corresponds to f32.105; inherited name: `decreaseSpeechRateHandler`.
    LowerTheSpeed,
    /// corresponds to f32.106; inherited name: `increaseSpeechRateHandler`.
    RaiseTheSpeed,
    /// corresponds to f32.107; inherited name: `decreaseSpeechPitchHandler`.
    LowerTheTone,
    /// corresponds to f32.108; inherited name: `increaseSpeechPitchHandler`.
    RaiseTheTone,
    /// corresponds to f32.109; inherited name: `decreaseSpeechInflectionHandler`.
    LowerTheInflection,
    /// corresponds to f32.110; inherited name: `increaseSpeechInflectionHandler`.
    RaiseTheInflection,
    /// corresponds to f32.111; inherited name: `decreaseSpeechVolumeHandler`.
    LowerTheVolume,
    /// corresponds to f32.112; inherited name: `increaseSpeechVolumeHandler`.
    RaiseTheVolume,
    /// corresponds to f32.113; inherited name: `changeNumberStyleHandler`.
    ChangeTheReadingOfNumbers,
    /// corresponds to f32.114; inherited name: `toggleSpeechVerbosityHandler`.
    ToggleVerbosityBriefANDDetailed,
    /// corresponds to f32.115; inherited name: `toggleSpeakingIndentationHandler`.
    ToggleReadingOfIndentation,
    /// corresponds to f32.116; inherited name: `toggleTableCellReadModeHandler`.
    ToggleReadCellORRow,
    /// corresponds to f32.117; inherited name: `toggle_speech_monitor`.
    ToggleTheMonitorOfSpeech,
    /// corresponds to f32.118; inherited name: `cycle_text_attribute_change_mode`.
    ChangeAsAnnounceAttributesOfText,
    /// corresponds to f32.119; inherited name: `structural_navigator_mode_cycle`.
    ChangeTheModeOfNavigationStructural,
    /// corresponds to f32.120; inherited name: `presentTimeHandler`.
    SayTheTime,
    /// corresponds to f32.121; inherited name: `presentDateHandler`.
    SayTheDate,
    /// corresponds to f32.122; inherited name: `present_battery_status`.
    SayTheStateOfTheBattery,
    /// corresponds to f32.123; inherited name: `present_cpu_and_memory_usage`.
    SayUseOfCpuANDMemory,
    /// corresponds to f32.124; inherited name: `present_modifier_keys_state`.
    SayTheStateOfTheModifiers,
    /// corresponds to f32.125; inherited name: `table_navigator_toggle_enabled`.
    ToggleTheNavigationOfTables,
    ReadTableHeaders,
    SetColumnHeadersRow,
    SetRowHeadersColumn,
    /// corresponds to f32.126; inherited name: `table_cell_left`.
    CellOfTheLeft,
    /// corresponds to f32.127; inherited name: `table_cell_right`.
    CellOfTheRight,
    /// corresponds to f32.128; inherited name: `table_cell_up`.
    CellOfUp,
    /// corresponds to f32.129; inherited name: `table_cell_down`.
    CellOfDown,
    /// corresponds to f32.130; inherited name: `table_cell_first`.
    FirstCellOfTheTable,
    /// corresponds to f32.131; inherited name: `table_cell_last`.
    LastCellOfTheTable,
    /// corresponds to f32.132; inherited name: `table_cell_beginning_of_row`.
    StartOfTheRow,
    /// corresponds to f32.133; inherited name: `table_cell_end_of_row`.
    FinalOfTheRow,
    /// corresponds to f32.134; inherited name: `table_cell_top_of_column`.
    UpOfTheColumn,
    /// corresponds to f32.135; inherited name: `table_cell_bottom_of_column`.
    DownOfTheColumn,
    /// corresponds to f32.136; inherited name: `set_dynamic_column_headers_row`.
    SetRowOfHeaders,
    /// corresponds to f32.137; inherited name: `clear_dynamic_column_headers_row`.
    RemoveRowOfHeaders,
    /// corresponds to f32.138; inherited name: `set_dynamic_row_headers_column`.
    SetColumnOfHeaders,
    /// corresponds to f32.139; inherited name: `clear_dynamic_row_headers_column`.
    RemoveColumnOfHeaders,
    /// corresponds to f32.140; inherited name: `cycleKeyEchoHandler`.
    ChangeTheEchoOfKeys,
    /// corresponds to f32.141; inherited name: `readCharAttributesHandler`.
    ReadAttributesOfCharacter,
    /// corresponds to f32.142; inherited name: `show_character_attributes`.
    ShowAttributesOfCharacter,
    /// corresponds to f32.143; inherited name: `presentSizeAndPositionHandler`.
    SaySizeANDPosition,
    /// corresponds to f32.144; inherited name: `getTitleHandler`.
    ReadTheTitle,
    /// corresponds to f32.145; inherited name: `getStatusBarHandler`.
    ReadTheBarOfState,
    /// corresponds to f32.146; inherited name: `present_default_button`.
    ReadTheButtonPerDefault,
    /// corresponds to f32.147; inherited name: `present_cell_formula`.
    ReadTheFormulaOfTheCell,
    /// corresponds to f32.148; inherited name: `whereAmIBasicHandler`.
    WhereIAmBasic,
    /// corresponds to f32.149; inherited name: `whereAmIDetailedHandler`.
    WhereIAmDetailed,
    /// corresponds to f32.150; inherited name: `whereAmILinkHandler`.
    ReadTheLinkCurrent,
    /// corresponds to f32.151; inherited name: `whereAmISelectionHandler`.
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
    /// corresponds to f32.156, f32.159, f32.162, f32.165, f32.168, f32.171, f32.174, f32.177, f32.180, f32.183, f32.186, f32.189, f32.192, f32.195, f32.198, f32.201, f32.204, f32.207, f32.210, f32.213, f32.216 and f32.219.
    ShowListStructural(StructuralElement),
    /// corresponds to f32.220.
    NavigateSeparator(NavigationDirection),
    /// corresponds to f32.221; groups the inherited names `previous_live_region`, `next_live_region` and `last_live_region`.
    MovePerRegionsLive(LiveRegionNavigation),
    /// corresponds to f32.222–f32.227; the level selects one of the six legacy commands per level.
    NavigateTitlePerLevel {
        tier: HeadingLevel,
        direction_value: NavigationDirection,
    },
    /// corresponds to f32.222–f32.227.
    ShowListOfTitlesPerLevel(HeadingLevel),
}
