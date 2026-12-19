//! Linux- and Windows-runnable tests for the pure logic of the Windows
//! window visibility (hide/show/restore) helper.

#[path = "../src/windows/window_visibility_logic.rs"]
mod window_visibility_logic;

use window_visibility_logic::{
    SW_HIDE, SW_RESTORE, SW_SHOW, WindowVisibilityOp, choose_show_command, map_is_window_result,
    select_operation, should_bring_to_foreground, validate_hwnd, was_previously_visible,
};

#[test]
fn show_window_constants_match_win32_values() {
    assert_eq!(SW_HIDE, 0);
    assert_eq!(SW_SHOW, 5);
    assert_eq!(SW_RESTORE, 9);
    assert_eq!(WindowVisibilityOp::Hide.show_window_command(), SW_HIDE);
    assert_eq!(WindowVisibilityOp::Show.show_window_command(), SW_SHOW);
    assert_eq!(
        WindowVisibilityOp::Restore.show_window_command(),
        SW_RESTORE
    );
}

#[test]
fn hide_selects_sw_hide_regardless_of_iconic_state() {
    assert_eq!(select_operation(false, false), WindowVisibilityOp::Hide);
    assert_eq!(select_operation(false, true), WindowVisibilityOp::Hide);
    assert_eq!(choose_show_command(false, false), SW_HIDE);
    assert_eq!(choose_show_command(false, true), SW_HIDE);
    assert!(!WindowVisibilityOp::Hide.raises_foreground());
    assert!(!should_bring_to_foreground(false));
}

#[test]
fn show_restores_iconic_window_and_shows_normal_window() {
    assert_eq!(select_operation(true, false), WindowVisibilityOp::Show);
    assert_eq!(select_operation(true, true), WindowVisibilityOp::Restore);
    assert_eq!(choose_show_command(true, false), SW_SHOW);
    assert_eq!(choose_show_command(true, true), SW_RESTORE);
    assert!(WindowVisibilityOp::Show.raises_foreground());
    assert!(WindowVisibilityOp::Restore.raises_foreground());
    assert!(should_bring_to_foreground(true));
}

#[test]
fn validate_hwnd_rejects_null() {
    let error = validate_hwnd(0).expect_err("null HWND is invalid");
    assert_eq!(error, window_visibility_logic::INVALID_HWND_REASON);
    assert!(error.contains("HWND"));
    assert!(validate_hwnd(1).is_ok());
    assert!(validate_hwnd(0x1234).is_ok());
}

#[test]
fn is_window_mapping_rejects_non_windows() {
    assert_eq!(map_is_window_result(true), Ok(()));
    let error = map_is_window_result(false).expect_err("IsWindow false must fail");
    assert_eq!(error, window_visibility_logic::NOT_A_WINDOW_REASON);
    assert!(error.contains("IsWindow"));
}

#[test]
fn show_window_zero_return_is_previously_hidden_not_error() {
    // ShowWindow returns nonzero when previously visible and zero when
    // previously hidden (or on failure); zero must not be treated as an error.
    assert!(was_previously_visible(1));
    assert!(!was_previously_visible(0));
}

#[test]
fn error_descriptions_are_clean() {
    assert_eq!(
        window_visibility_logic::describe_win32_error(0),
        "unknown Windows error"
    );
    assert_eq!(
        window_visibility_logic::describe_win32_error(1400),
        "Windows error 1400"
    );
    let formatted = window_visibility_logic::format_operation_error("SetForegroundWindow", 5);
    assert!(formatted.contains("SetForegroundWindow failed"));
    assert!(formatted.contains("Windows error 5"));
}

#[test]
fn hide_show_restore_lifecycle_matches_tray_semantics() {
    // Hide to tray from normal window -> SW_HIDE, no foreground call.
    let hide = select_operation(false, false);
    assert_eq!(hide.show_window_command(), SW_HIDE);
    assert!(!hide.raises_foreground());

    // Restore from tray after GPUI minimize (iconic) -> SW_RESTORE + foreground.
    let restore = select_operation(true, true);
    assert_eq!(restore.show_window_command(), SW_RESTORE);
    assert!(restore.raises_foreground());

    // Show from tray while still normal -> SW_SHOW + foreground.
    let show = select_operation(true, false);
    assert_eq!(show.show_window_command(), SW_SHOW);
    assert!(show.raises_foreground());

    // Raising/showing an already visible iconic window still restores it.
    assert_eq!(choose_show_command(true, true), SW_RESTORE);
    // Hiding an iconic window uses SW_HIDE, not SW_RESTORE.
    assert_eq!(choose_show_command(false, true), SW_HIDE);
}
