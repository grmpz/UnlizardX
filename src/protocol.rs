//! Wire format of the 2026 Steam Controller ("Triton").
//! Reference: SDL's src/joystick/hidapi/SDL_hidapi_steam_triton.c

use hidapi::{DeviceInfo, HidDevice, HidResult};
use vigem_client::{XButtons, XGamepad};

pub const VALVE_VID: u16 = 0x28DE;
const PID_WIRED: u16 = 0x1302;
const PID_BLUETOOTH: u16 = 0x1303;
const PID_PUCK: u16 = 0x1304;
const PID_NEREID_DONGLE: u16 = 0x1305;

const DEADZONE: u16 = 2500; // filters resting stick drift (~7.6%)

pub enum Report {
    State(XGamepad),
    Disconnected,
    Other,
}

/// True for the vendor-defined interface that carries a controller's raw input.
/// A puck exposes four of these (interfaces 2-5), one per paired controller.
pub fn is_controller_interface(d: &DeviceInfo) -> bool {
    if d.vendor_id() != VALVE_VID || d.usage_page() != 0xFF00 || d.usage() != 0x0001 {
        return false;
    }
    match d.product_id() {
        PID_WIRED | PID_BLUETOOTH => true,
        PID_PUCK | PID_NEREID_DONGLE => (2..=5).contains(&d.interface_number()),
        _ => false,
    }
}

/// Turns off the built-in keyboard/mouse emulation ("lizard mode").
///
/// This has to be a *feature* report with report ID 1. The puck also accepts the
/// same bytes as an output report and reports success, but ignores them.
/// A watchdog in the controller turns lizard mode back on, so this must be
/// repeated for as long as we own the controller.
pub fn disable_lizard_mode(dev: &HidDevice) -> HidResult<()> {
    const REPORT_ID: u8 = 1;
    const SET_SETTINGS_VALUES: u8 = 0x87;
    const SETTING_LIZARD_MODE: u8 = 9;

    let mut buf = [0u8; 64];
    // id, command, payload length, setting, value (u16 LE, 0 = off)
    buf[..6].copy_from_slice(&[REPORT_ID, SET_SETTINGS_VALUES, 3, SETTING_LIZARD_MODE, 0, 0]);
    dev.send_feature_report(&buf)
}

pub fn parse_report(buf: &[u8]) -> Report {
    match buf {
        // USB, Bluetooth and timestamped layouts are identical up to the sticks.
        [0x42 | 0x45 | 0x47, ..] if buf.len() >= 18 => Report::State(map_state(buf)),
        // Wireless status; 1 = disconnected, 2 = connected
        [0x46 | 0x79, 1, ..] => Report::Disconnected,
        _ => Report::Other,
    }
}

fn apply_deadzone(v: i16) -> i16 {
    // unsigned_abs: i16::MIN.abs() overflows, which made full left/down read as 0
    if v.unsigned_abs() < DEADZONE { 0 } else { v }
}

fn scale_trigger(raw: i16) -> u8 {
    // raw is 0..=32767; XInput trigger is 0..=255
    (raw.max(0) >> 7) as u8
}

fn map_state(buf: &[u8]) -> XGamepad {
    const BUTTONS: [(u32, u16); 15] = [
        (0x0000_0001, XButtons::A),
        (0x0000_0002, XButtons::B),
        (0x0000_0004, XButtons::X),
        (0x0000_0008, XButtons::Y),
        (0x0000_0020, XButtons::RTHUMB),
        (0x0000_0040, XButtons::START),
        (0x0000_0200, XButtons::RB),
        (0x0000_0400, XButtons::DOWN),
        (0x0000_0800, XButtons::RIGHT),
        (0x0000_1000, XButtons::LEFT),
        (0x0000_2000, XButtons::UP),
        (0x0000_4000, XButtons::BACK),
        (0x0000_8000, XButtons::LTHUMB),
        (0x0001_0000, XButtons::GUIDE),
        (0x0008_0000, XButtons::LB),
    ];

    let raw = u32::from_le_bytes([buf[2], buf[3], buf[4], buf[5]]);
    let buttons = BUTTONS
        .iter()
        .filter(|(bit, _)| raw & bit != 0)
        .fold(0, |acc, (_, button)| acc | button);
    let axis = |i: usize| i16::from_le_bytes([buf[i], buf[i + 1]]);

    XGamepad {
        buttons: XButtons(buttons),
        left_trigger: scale_trigger(axis(6)),
        right_trigger: scale_trigger(axis(8)),
        thumb_lx: apply_deadzone(axis(10)),
        thumb_ly: apply_deadzone(axis(12)),
        thumb_rx: apply_deadzone(axis(14)),
        thumb_ry: apply_deadzone(axis(16)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(edit: impl Fn(&mut [u8; 54])) -> XGamepad {
        let mut buf = [0u8; 54];
        buf[0] = 0x42;
        edit(&mut buf);
        match parse_report(&buf) {
            Report::State(pad) => pad,
            _ => panic!("expected a state report"),
        }
    }

    #[test]
    fn full_negative_stick_is_not_swallowed_by_deadzone() {
        let pad = state(|b| b[10..12].copy_from_slice(&i16::MIN.to_le_bytes()));
        assert_eq!(pad.thumb_lx, i16::MIN);
    }

    #[test]
    fn resting_drift_is_filtered() {
        let pad = state(|b| b[16..18].copy_from_slice(&880i16.to_le_bytes()));
        assert_eq!(pad.thumb_ry, 0);
    }

    #[test]
    fn trigger_range() {
        let pad = state(|b| {
            b[6..8].copy_from_slice(&i16::MAX.to_le_bytes());
            b[8..10].copy_from_slice(&(-1i16).to_le_bytes());
        });
        assert_eq!((pad.left_trigger, pad.right_trigger), (255, 0));
    }

    #[test]
    fn buttons_map_to_xbox() {
        let pad = state(|b| {
            b[2] = 0x01;
            b[4] = 0x08;
        });
        assert_eq!(pad.buttons.raw, XButtons::A | XButtons::LB);
    }

    #[test]
    fn short_and_status_reports() {
        assert!(matches!(parse_report(&[0x42, 0, 0]), Report::Other));
        assert!(matches!(parse_report(&[]), Report::Other));
        assert!(matches!(parse_report(&[0x79, 1]), Report::Disconnected));
        assert!(matches!(parse_report(&[0x79, 2]), Report::Other));
    }
}
