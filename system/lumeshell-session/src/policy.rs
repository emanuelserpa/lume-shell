use crate::compositor::{Actions, INTERNAL_MONITOR};
use crate::netlink::{KernelUeventSocket, UeventSubsystem};
use crate::sysfs::SystemState;
use std::thread;
use std::time::Duration;

const MONITOR_SETTLE_MS: u64 = 1000;
const UNPLUG_DEBOUNCE_MS: u64 = 450;

pub fn has_external_monitor(sys: &dyn SystemState, actions: &dyn Actions) -> bool {
    if sys.has_external_drm() {
        return true;
    }
    let monitors = actions.query_monitors();
    if monitors.is_empty() {
        return false;
    }
    monitors.iter().any(|name| name != INTERNAL_MONITOR) || monitors.len() > 1
}

pub fn handle_lid_close(sys: &dyn SystemState, actions: &dyn Actions) {
    if has_external_monitor(sys, actions) {
        actions.set_animations(false);
        actions.set_monitor_disabled(INTERNAL_MONITOR, true);
        thread::sleep(Duration::from_millis(MONITOR_SETTLE_MS));
        for monitor in actions.query_monitors() {
            if monitor != INTERNAL_MONITOR {
                actions.set_monitor_position(&monitor, "0x0");
            }
        }
        actions.set_animations(true);
    } else if sys.is_on_ac() {
        actions.pause_media_and_lock();
        actions.dpms(false);
    } else {
        actions.suspend();
    }
}

pub fn handle_lid_open(sys: &dyn SystemState, actions: &dyn Actions) {
    let monitors = actions.query_monitors();
    let internal_missing = !monitors.is_empty() && !monitors.iter().any(|m| m == INTERNAL_MONITOR);
    let external_connected = sys.has_external_drm()
        || monitors.iter().any(|m| m != INTERNAL_MONITOR)
        || monitors.len() > 1;

    if external_connected || internal_missing {
        actions.set_animations(false);
        for monitor in &monitors {
            if monitor != INTERNAL_MONITOR {
                actions.set_monitor_position(monitor, "1920x0");
            }
        }
        actions.set_monitor_disabled(INTERNAL_MONITOR, false);
        thread::sleep(Duration::from_millis(MONITOR_SETTLE_MS));
        actions.set_monitor_position(INTERNAL_MONITOR, "0x0");
        actions.set_animations(true);
    }

    actions.dpms(true);
}

pub fn handle_idle_suspend(sys: &dyn SystemState, actions: &dyn Actions) {
    if !sys.is_on_ac() {
        actions.suspend();
    }
}

pub fn should_suspend_on_transition(
    prev_on_ac: bool,
    prev_ext_drm: bool,
    event: UeventSubsystem,
    curr_on_ac: bool,
    curr_ext_drm: bool,
    lid_closed: bool,
) -> bool {
    let unplugged_ac = matches!(event, UeventSubsystem::PowerSupply) && prev_on_ac && !curr_on_ac;
    let unplugged_ext = matches!(event, UeventSubsystem::Drm) && prev_ext_drm && !curr_ext_drm;
    (unplugged_ac || unplugged_ext) && !curr_on_ac && lid_closed && !curr_ext_drm
}

pub fn run_netlink_loop(
    sys: &dyn SystemState,
    actions: &dyn Actions,
    emit: &dyn Fn(&str),
) -> std::io::Result<()> {
    let sock = KernelUeventSocket::open()?;
    let mut prev_ac = sys.is_on_ac();
    let mut prev_ext = sys.has_external_drm();

    emit(&format!(
        r#"{{"type":"ready","on_ac":{prev_ac},"lid_closed":{},"external_drm":{prev_ext}}}"#,
        sys.is_lid_closed()
    ));

    loop {
        let event = sock.next_relevant()?;
        let curr_ac = sys.is_on_ac();
        let curr_ext = sys.has_external_drm();

        let relevant_drop = matches!(event, UeventSubsystem::PowerSupply) && prev_ac && !curr_ac
            || matches!(event, UeventSubsystem::Drm) && prev_ext && !curr_ext;

        if relevant_drop {
            // Let USB-C PD and DisplayPort Alt Mode link teardown settle together.
            thread::sleep(Duration::from_millis(UNPLUG_DEBOUNCE_MS));
            let settled_ac = sys.is_on_ac();
            let settled_ext = sys.has_external_drm();
            let lid_closed = sys.is_lid_closed();
            emit(&format!(
                r#"{{"type":"power","on_ac":{settled_ac},"lid_closed":{lid_closed},"external_drm":{settled_ext}}}"#
            ));
            if should_suspend_on_transition(
                prev_ac,
                prev_ext,
                event,
                settled_ac,
                settled_ext,
                lid_closed,
            ) {
                eprintln!("lumeshell-session: AC/dock unplugged while lid closed -> suspending");
                actions.suspend();
            }
            prev_ac = settled_ac;
            prev_ext = settled_ext;
        } else {
            if curr_ac != prev_ac || curr_ext != prev_ext {
                emit(&format!(
                    r#"{{"type":"power","on_ac":{curr_ac},"lid_closed":{},"external_drm":{curr_ext}}}"#,
                    sys.is_lid_closed()
                ));
            }
            prev_ac = curr_ac;
            prev_ext = curr_ext;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct MockSys {
        on_ac: bool,
        lid_closed: bool,
        ext_drm: bool,
    }

    impl SystemState for MockSys {
        fn is_on_ac(&self) -> bool {
            self.on_ac
        }
        fn is_lid_closed(&self) -> bool {
            self.lid_closed
        }
        fn has_external_drm(&self) -> bool {
            self.ext_drm
        }
    }

    #[derive(Default)]
    struct MockActions {
        monitors: Vec<String>,
        calls: Mutex<Vec<String>>,
    }

    impl Actions for MockActions {
        fn query_monitors(&self) -> Vec<String> {
            self.monitors.clone()
        }
        fn set_animations(&self, enabled: bool) {
            self.calls.lock().unwrap().push(format!("anim:{enabled}"));
        }
        fn set_monitor_disabled(&self, output: &str, disabled: bool) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("disabled:{output}:{disabled}"));
        }
        fn set_monitor_position(&self, output: &str, position: &str) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("pos:{output}:{position}"));
        }
        fn dpms(&self, on: bool) {
            self.calls.lock().unwrap().push(format!("dpms:{on}"));
        }
        fn pause_media_and_lock(&self) {
            self.calls.lock().unwrap().push("lock".to_string());
        }
        fn lock_and_wait_for_sleep(&self) {
            self.calls.lock().unwrap().push("lock_sleep".to_string());
        }
        fn suspend(&self) {
            self.calls.lock().unwrap().push("suspend".to_string());
        }
    }

    #[test]
    fn lid_close_on_ac_locks_and_blanks_without_suspending() {
        let sys = MockSys {
            on_ac: true,
            lid_closed: true,
            ext_drm: false,
        };
        let actions = MockActions::default();
        handle_lid_close(&sys, &actions);
        assert_eq!(
            *actions.calls.lock().unwrap(),
            vec!["lock".to_string(), "dpms:false".to_string()]
        );
    }

    #[test]
    fn lid_close_on_battery_suspends() {
        let sys = MockSys {
            on_ac: false,
            lid_closed: true,
            ext_drm: false,
        };
        let actions = MockActions::default();
        handle_lid_close(&sys, &actions);
        assert_eq!(*actions.calls.lock().unwrap(), vec!["suspend".to_string()]);
    }

    #[test]
    fn lid_open_without_clamshell_only_enables_dpms() {
        let sys = MockSys {
            on_ac: true,
            lid_closed: false,
            ext_drm: false,
        };
        let actions = MockActions {
            monitors: vec![INTERNAL_MONITOR.to_string()],
            calls: Mutex::new(Vec::new()),
        };
        handle_lid_open(&sys, &actions);
        assert_eq!(*actions.calls.lock().unwrap(), vec!["dpms:true".to_string()]);
    }

    #[test]
    fn idle_suspend_respects_ac_state() {
        let ac_sys = MockSys {
            on_ac: true,
            lid_closed: false,
            ext_drm: false,
        };
        let ac_actions = MockActions::default();
        handle_idle_suspend(&ac_sys, &ac_actions);
        assert!(ac_actions.calls.lock().unwrap().is_empty());

        let bat_sys = MockSys {
            on_ac: false,
            lid_closed: false,
            ext_drm: false,
        };
        let bat_actions = MockActions::default();
        handle_idle_suspend(&bat_sys, &bat_actions);
        assert_eq!(
            *bat_actions.calls.lock().unwrap(),
            vec!["suspend".to_string()]
        );
    }

    #[test]
    fn unplug_transition_suspends_only_when_closed_on_battery_without_external() {
        assert!(should_suspend_on_transition(
            true,
            false,
            UeventSubsystem::PowerSupply,
            false,
            false,
            true
        ));
        assert!(should_suspend_on_transition(
            false,
            true,
            UeventSubsystem::Drm,
            false,
            false,
            true
        ));
        assert!(!should_suspend_on_transition(
            true,
            false,
            UeventSubsystem::PowerSupply,
            false,
            false,
            false
        ));
        assert!(!should_suspend_on_transition(
            true,
            true,
            UeventSubsystem::PowerSupply,
            false,
            true,
            true
        ));
        assert!(!should_suspend_on_transition(
            false,
            false,
            UeventSubsystem::PowerSupply,
            false,
            false,
            true
        ));
    }
}
