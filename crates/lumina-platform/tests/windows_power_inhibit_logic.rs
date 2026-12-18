//! Linux-runnable tests for the pure logic of the Windows idle inhibit,
//! power and always-on-top modules.

#[path = "../src/windows/always_on_top_logic.rs"]
mod always_on_top_logic;
#[path = "../src/windows/inhibit_logic.rs"]
mod inhibit_logic;
#[path = "../src/windows/power_logic.rs"]
mod power_logic;

use inhibit_logic::{InhibitAction, InhibitState};
use lumina_platform::power::PowerAction;

#[test]
fn inhibit_flag_constants_match_win32_values() {
    assert_eq!(inhibit_logic::ES_CONTINUOUS, 0x8000_0000);
    assert_eq!(inhibit_logic::ES_SYSTEM_REQUIRED, 0x0000_0001);
    assert_eq!(inhibit_logic::ES_DISPLAY_REQUIRED, 0x0000_0002);
    assert_eq!(
        inhibit_logic::ACTIVE_FLAGS,
        inhibit_logic::ES_CONTINUOUS
            | inhibit_logic::ES_SYSTEM_REQUIRED
            | inhibit_logic::ES_DISPLAY_REQUIRED
    );
    assert_eq!(inhibit_logic::ACTIVE_FLAGS, 0x8000_0003);
    assert_eq!(inhibit_logic::RELEASED_FLAGS, 0x8000_0000);
    assert_eq!(
        inhibit_logic::flags_for_active(true),
        inhibit_logic::ACTIVE_FLAGS
    );
    assert_eq!(
        inhibit_logic::flags_for_active(false),
        inhibit_logic::RELEASED_FLAGS
    );
}

#[test]
fn inhibit_state_transitions_are_idempotent() {
    let mut state = InhibitState::new();
    assert!(!state.is_active());
    assert!(!state.is_shut_down());
    assert_eq!(state.flags(), inhibit_logic::RELEASED_FLAGS);

    // Releasing an already inactive inhibitor is a no-op.
    assert_eq!(state.set_active(false), InhibitAction::None);

    assert_eq!(
        state.set_active(true),
        InhibitAction::SetFlags(inhibit_logic::ACTIVE_FLAGS)
    );
    assert!(state.is_active());
    assert_eq!(state.flags(), inhibit_logic::ACTIVE_FLAGS);

    assert_eq!(state.set_active(true), InhibitAction::None);

    assert_eq!(
        state.set_active(false),
        InhibitAction::SetFlags(inhibit_logic::RELEASED_FLAGS)
    );
    assert!(!state.is_active());
    assert_eq!(state.set_active(false), InhibitAction::None);

    assert_eq!(
        state.set_active(true),
        InhibitAction::SetFlags(inhibit_logic::ACTIVE_FLAGS)
    );
}

#[test]
fn inhibit_shutdown_releases_once_and_is_terminal() {
    let mut active = InhibitState::new();
    active.set_active(true);
    assert_eq!(
        active.shutdown(),
        InhibitAction::SetFlags(inhibit_logic::RELEASED_FLAGS)
    );
    assert!(active.is_shut_down());
    assert!(!active.is_active());
    assert_eq!(active.shutdown(), InhibitAction::None);
    assert_eq!(active.set_active(true), InhibitAction::None);
    assert!(!active.is_active());

    let mut inactive = InhibitState::new();
    assert_eq!(inactive.shutdown(), InhibitAction::None);
    assert!(inactive.is_shut_down());
    assert_eq!(inactive.set_active(true), InhibitAction::None);
}

#[test]
fn power_action_labels_match_shared_contract() {
    assert_eq!(power_logic::ACTION_SUSPEND, PowerAction::Suspend.as_str());
    assert_eq!(
        power_logic::ACTION_LOCK_SCREEN,
        PowerAction::LockScreen.as_str()
    );
    assert_eq!(
        power_logic::action_description(power_logic::ACTION_SUSPEND),
        "system suspend"
    );
    assert_eq!(
        power_logic::action_description(power_logic::ACTION_LOCK_SCREEN),
        "lock screen"
    );
    assert_eq!(
        power_logic::action_description("custom_action"),
        "custom_action"
    );
}

#[test]
fn power_suspend_flags_are_non_forced_ram_suspend() {
    let hibernate = std::hint::black_box(power_logic::SUSPEND_HIBERNATE);
    let force = std::hint::black_box(power_logic::SUSPEND_FORCE);
    let wake_events_disabled = std::hint::black_box(power_logic::SUSPEND_WAKE_EVENTS_DISABLED);
    assert!(!hibernate);
    assert!(!force);
    assert!(!wake_events_disabled);
}

#[test]
fn power_error_classification_and_messages() {
    use power_logic::PowerErrorKind;

    assert_eq!(
        power_logic::classify_error(Some(power_logic::ERROR_ACCESS_DENIED)),
        PowerErrorKind::AccessDenied
    );
    assert_eq!(
        power_logic::classify_error(Some(power_logic::ERROR_PRIVILEGE_NOT_HELD)),
        PowerErrorKind::AccessDenied
    );
    assert_eq!(
        power_logic::classify_error(Some(power_logic::ERROR_NOT_SUPPORTED)),
        PowerErrorKind::NotSupported
    );
    assert_eq!(
        power_logic::classify_error(Some(power_logic::ERROR_CALL_NOT_IMPLEMENTED)),
        PowerErrorKind::NotSupported
    );
    assert_eq!(power_logic::classify_error(Some(87)), PowerErrorKind::Other);
    assert_eq!(power_logic::classify_error(None), PowerErrorKind::Other);

    let denied = power_logic::format_error(
        power_logic::ACTION_SUSPEND,
        Some(power_logic::ERROR_ACCESS_DENIED),
    );
    assert!(denied.contains("system suspend"));
    assert!(denied.contains("permission denied"));
    assert!(denied.contains("5"));

    let unsupported = power_logic::format_error(
        power_logic::ACTION_LOCK_SCREEN,
        Some(power_logic::ERROR_NOT_SUPPORTED),
    );
    assert!(unsupported.contains("lock screen"));
    assert!(unsupported.contains("not supported"));
    assert!(unsupported.contains("50"));

    let other = power_logic::format_error(power_logic::ACTION_SUSPEND, Some(87));
    assert!(other.contains("system suspend failed"));
    assert!(other.contains("Windows error 87"));

    let missing = power_logic::error_detail(None);
    assert!(missing.contains("unknown Windows error"));

    assert_eq!(
        power_logic::map_call_result(power_logic::ACTION_SUSPEND, true, None),
        Ok(())
    );
    assert_eq!(
        power_logic::map_call_result(
            power_logic::ACTION_SUSPEND,
            true,
            Some(power_logic::ERROR_ACCESS_DENIED)
        ),
        Ok(())
    );
    let err = power_logic::map_call_result(
        power_logic::ACTION_LOCK_SCREEN,
        false,
        Some(power_logic::ERROR_ACCESS_DENIED),
    )
    .expect_err("failed lock screen must return a clean error");
    assert!(err.contains("lock screen failed"));
    assert!(err.contains("permission denied"));
}

#[test]
fn always_on_top_style_constants_match_win32_values() {
    assert_eq!(always_on_top_logic::WS_EX_TOPMOST, 0x0000_0008);
    assert_eq!(always_on_top_logic::SWP_NOSIZE, 0x0001);
    assert_eq!(always_on_top_logic::SWP_NOMOVE, 0x0002);
    assert_eq!(always_on_top_logic::SWP_NOACTIVATE, 0x0010);
    assert_eq!(always_on_top_logic::SWP_NOOWNERZORDER, 0x0200);
    assert_eq!(always_on_top_logic::SET_WINDOW_POS_FLAGS, 0x0213);
}

#[test]
fn compute_ex_style_sets_and_clears_only_topmost() {
    let base = 0x0004_0080; // WS_EX_APPWINDOW | WS_EX_TOOLWINDOW-like bits.
    assert!(!always_on_top_logic::is_topmost(base));

    let pinned = always_on_top_logic::compute_ex_style(base, true);
    assert_eq!(pinned, base | 0x8);
    assert!(always_on_top_logic::is_topmost(pinned));
    assert_eq!(always_on_top_logic::compute_ex_style(pinned, true), pinned);

    let restored = always_on_top_logic::compute_ex_style(pinned, false);
    assert_eq!(restored, base);
    assert!(!always_on_top_logic::is_topmost(restored));
    assert_eq!(
        always_on_top_logic::compute_ex_style(restored, false),
        restored
    );

    let only_topmost = always_on_top_logic::compute_ex_style(0, true);
    assert_eq!(only_topmost, 0x8);
    assert_eq!(
        always_on_top_logic::compute_ex_style(only_topmost, false),
        0
    );
}

#[test]
fn validate_hwnd_rejects_null() {
    let err = always_on_top_logic::validate_hwnd(0).expect_err("null HWND is invalid");
    assert_eq!(err, always_on_top_logic::INVALID_HWND_REASON);
    assert!(err.contains("HWND"));
    assert!(always_on_top_logic::validate_hwnd(1).is_ok());
    assert!(always_on_top_logic::validate_hwnd(0x1234).is_ok());
}

#[test]
fn window_error_classification_and_call_mapping() {
    use always_on_top_logic::WindowErrorKind;

    assert_eq!(
        always_on_top_logic::classify_error(6),
        WindowErrorKind::InvalidWindowHandle
    );
    assert_eq!(
        always_on_top_logic::classify_error(1400),
        WindowErrorKind::InvalidWindowHandle
    );
    assert_eq!(
        always_on_top_logic::classify_error(5),
        WindowErrorKind::AccessDenied
    );
    assert_eq!(
        always_on_top_logic::classify_error(50),
        WindowErrorKind::NotSupported
    );
    assert_eq!(
        always_on_top_logic::classify_error(120),
        WindowErrorKind::NotSupported
    );
    assert_eq!(
        always_on_top_logic::classify_error(0),
        WindowErrorKind::Other
    );
    assert_eq!(
        always_on_top_logic::classify_error(87),
        WindowErrorKind::Other
    );

    assert!(always_on_top_logic::describe_error(1400).contains("invalid window handle"));
    assert!(always_on_top_logic::describe_error(1400).contains("1400"));
    assert!(always_on_top_logic::describe_error(5).contains("permission denied"));
    assert!(always_on_top_logic::describe_error(50).contains("not supported"));
    assert!(always_on_top_logic::describe_error(87).contains("87"));
    assert_eq!(
        always_on_top_logic::describe_error(0),
        "unknown Windows error"
    );

    let formatted =
        always_on_top_logic::format_operation_error("updating window extended style", 1400);
    assert!(formatted.contains("updating window extended style failed"));
    assert!(formatted.contains("invalid window handle"));

    // Style getters/setters may validly return 0 when GetLastError is 0.
    assert_eq!(
        always_on_top_logic::check_style_call("read style", 0, 0),
        Ok(())
    );
    assert_eq!(
        always_on_top_logic::check_style_call("read style", 0x80, 0),
        Ok(())
    );
    let style_err = always_on_top_logic::check_style_call("read style", 0, 1400)
        .expect_err("zero result with nonzero error must fail");
    assert!(style_err.contains("read style failed"));
    assert!(style_err.contains("invalid window handle"));

    assert_eq!(always_on_top_logic::map_window_pos_result(true, 0), Ok(()));
    let pos_err = always_on_top_logic::map_window_pos_result(false, 5)
        .expect_err("failed SetWindowPos must fail");
    assert!(pos_err.contains("updating window z-order failed"));
    assert!(pos_err.contains("permission denied"));
    let pos_unknown = always_on_top_logic::map_window_pos_result(false, 0)
        .expect_err("failed SetWindowPos with no error code must fail");
    assert!(pos_unknown.contains("unknown Windows error"));
}

#[test]
fn p1_playback_inhibit_and_fullscreen_style_lifecycle() {
    // Playback start acquires idle inhibition once; repeated active updates are
    // no-ops; stop releases with ES_CONTINUOUS.
    let mut inhibit = InhibitState::new();
    assert_eq!(
        inhibit.set_active(true),
        InhibitAction::SetFlags(inhibit_logic::ACTIVE_FLAGS)
    );
    assert_eq!(inhibit.set_active(true), InhibitAction::None);
    assert_eq!(inhibit.flags(), inhibit_logic::ACTIVE_FLAGS);
    assert_eq!(
        inhibit.set_active(false),
        InhibitAction::SetFlags(inhibit_logic::RELEASED_FLAGS)
    );
    assert_eq!(inhibit.flags(), inhibit_logic::RELEASED_FLAGS);

    // Shutdown is terminal even if playback was active and never re-inhibits.
    assert_eq!(
        inhibit.set_active(true),
        InhibitAction::SetFlags(inhibit_logic::ACTIVE_FLAGS)
    );
    assert_eq!(
        inhibit.shutdown(),
        InhibitAction::SetFlags(inhibit_logic::RELEASED_FLAGS)
    );
    assert_eq!(inhibit.flags(), inhibit_logic::RELEASED_FLAGS);
    assert_eq!(inhibit.set_active(true), InhibitAction::None);
    assert_eq!(inhibit.shutdown(), InhibitAction::None);

    // Fullscreen/always-on-top toggles only WS_EX_TOPMOST and preserves every
    // other extended-style bit across the full u32 range.
    for base in [0u32, 0x0004_0080, 0x0000_0008, 0xFFFF_FFF7, u32::MAX] {
        let pinned = always_on_top_logic::compute_ex_style(base, true);
        assert_eq!(pinned, base | always_on_top_logic::WS_EX_TOPMOST);
        assert!(always_on_top_logic::is_topmost(pinned));
        let restored = always_on_top_logic::compute_ex_style(pinned, false);
        assert_eq!(restored, base & !always_on_top_logic::WS_EX_TOPMOST);
        assert!(!always_on_top_logic::is_topmost(restored));
    }
    assert_eq!(
        always_on_top_logic::SET_WINDOW_POS_FLAGS,
        always_on_top_logic::SWP_NOSIZE
            | always_on_top_logic::SWP_NOMOVE
            | always_on_top_logic::SWP_NOACTIVATE
            | always_on_top_logic::SWP_NOOWNERZORDER
    );

    // Style helpers treat nonzero results as success regardless of stale
    // GetLastError values; SetWindowPos failure always reports an error.
    assert_eq!(
        always_on_top_logic::check_style_call("set style", 0x80, 5),
        Ok(())
    );
    assert_eq!(always_on_top_logic::map_window_pos_result(true, 5), Ok(()));
    assert!(always_on_top_logic::map_window_pos_result(false, 1400).is_err());
}

#[test]
fn p2_mini_fullscreen_topmost_and_inhibit_transitions() {
    use always_on_top_logic as aot;

    // Realistic extended style bits: WS_EX_ACCEPTFILES | WS_EX_APPWINDOW |
    // WS_EX_LAYERED.
    let base = 0x0000_0010u32 | 0x0004_0000u32 | 0x0008_0000u32;

    // Entering Mini Player with mini_player_always_on_top pins the window and
    // exit restores the pre-mini non-topmost state; other bits survive.
    let mini_pinned = aot::compute_ex_style(base, true);
    assert!(aot::is_topmost(mini_pinned));
    assert_eq!(mini_pinned & !aot::WS_EX_TOPMOST, base);
    let restored = aot::compute_ex_style(mini_pinned, false);
    assert_eq!(restored, base);
    assert!(!aot::is_topmost(restored));

    // User pin toggles before/after fullscreen only flip WS_EX_TOPMOST.
    let fullscreen_pinned = aot::compute_ex_style(restored, true);
    assert_eq!(fullscreen_pinned, base | aot::WS_EX_TOPMOST);
    assert_eq!(aot::compute_ex_style(fullscreen_pinned, false), base);
    let already_topmost = base | aot::WS_EX_TOPMOST;
    let unpinned = aot::compute_ex_style(already_topmost, false);
    assert_eq!(unpinned, base);
    assert_eq!(aot::compute_ex_style(unpinned, true), already_topmost);

    // Invalid HWND and Win32 style/z-order failures return clean errors so
    // callers can keep the logical always-on-top state unchanged.
    assert!(aot::validate_hwnd(0).is_err());
    assert!(aot::check_style_call("set always on top", 0, 1400).is_err());
    assert!(aot::map_window_pos_result(false, 1400).is_err());
    assert!(aot::map_window_pos_result(false, 0).is_err());
    assert_eq!(aot::map_window_pos_result(true, 0), Ok(()));

    // Idle inhibition follows playing-with-media only: play -> pause -> resume
    // -> stop releases on every non-playing transition; shutdown is terminal.
    let mut inhibit = InhibitState::new();
    let calls = vec![
        (inhibit.set_active(true), inhibit.flags()),
        (inhibit.set_active(true), inhibit.flags()),
        (inhibit.set_active(false), inhibit.flags()),
        (inhibit.set_active(true), inhibit.flags()),
        (inhibit.set_active(false), inhibit.flags()),
        (inhibit.set_active(true), inhibit.flags()),
        (inhibit.shutdown(), inhibit.flags()),
    ];
    assert_eq!(
        calls,
        vec![
            (
                InhibitAction::SetFlags(inhibit_logic::ACTIVE_FLAGS),
                inhibit_logic::ACTIVE_FLAGS
            ),
            (InhibitAction::None, inhibit_logic::ACTIVE_FLAGS),
            (
                InhibitAction::SetFlags(inhibit_logic::RELEASED_FLAGS),
                inhibit_logic::RELEASED_FLAGS
            ),
            (
                InhibitAction::SetFlags(inhibit_logic::ACTIVE_FLAGS),
                inhibit_logic::ACTIVE_FLAGS
            ),
            (
                InhibitAction::SetFlags(inhibit_logic::RELEASED_FLAGS),
                inhibit_logic::RELEASED_FLAGS
            ),
            (
                InhibitAction::SetFlags(inhibit_logic::ACTIVE_FLAGS),
                inhibit_logic::ACTIVE_FLAGS
            ),
            (
                InhibitAction::SetFlags(inhibit_logic::RELEASED_FLAGS),
                inhibit_logic::RELEASED_FLAGS
            ),
        ]
    );
    assert_eq!(inhibit.set_active(true), InhibitAction::None);
    assert_eq!(inhibit.flags(), inhibit_logic::RELEASED_FLAGS);
}
