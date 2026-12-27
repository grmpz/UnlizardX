#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod protocol;

use bridge::BridgeStatus;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::thread;
use std::time::Duration;
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, TrayIconBuilder,
};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
};

const APP_NAME: &str = "UnlizardX";

fn tooltip(status: BridgeStatus) -> String {
    match status {
        BridgeStatus::NoDriver => format!("{APP_NAME}: ViGEmBus driver not found"),
        BridgeStatus::Waiting => format!("{APP_NAME}: Waiting for Steam Controller"),
        BridgeStatus::Active(1) => format!("{APP_NAME}: Active (1 controller)"),
        BridgeStatus::Active(n) => format!("{APP_NAME}: Active ({n} controllers)"),
        BridgeStatus::Yielded => format!("{APP_NAME}: Yielded to Steam"),
    }
}

fn status_color(status: BridgeStatus) -> [u8; 4] {
    match status {
        BridgeStatus::NoDriver => [231, 76, 60, 255],   // red
        BridgeStatus::Waiting => [140, 145, 155, 255],  // gray
        BridgeStatus::Active(_) => [46, 204, 113, 255], // green
        BridgeStatus::Yielded => [241, 196, 15, 255],   // amber
    }
}

fn make_dot_icon(color: [u8; 4]) -> Icon {
    const SIZE: usize = 32;
    let mut pixels = vec![0u8; SIZE * SIZE * 4];
    let center = (SIZE as f32 - 1.0) / 2.0;
    let radius = 12.0_f32;
    let border = 14.0_f32;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * SIZE + x) * 4;

            if dist <= radius {
                pixels[idx..idx + 4].copy_from_slice(&color);
            } else if dist <= border {
                pixels[idx..idx + 4].copy_from_slice(&[24, 24, 28, 255]);
            }
        }
    }

    Icon::from_rgba(pixels, SIZE as u32, SIZE as u32).expect("Failed to create tray icon")
}

/// Two copies would each plug in a virtual pad for the same controller.
/// The mutex is deliberately held until the process exits.
fn already_running() -> bool {
    let name: Vec<u16> = format!("{APP_NAME}-single-instance\0").encode_utf16().collect();
    unsafe {
        CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        GetLastError() == ERROR_ALREADY_EXISTS
    }
}

fn pump_win32_messages() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn main() {
    if already_running() {
        return;
    }

    let menu = Menu::new();
    let status_item = MenuItem::new(tooltip(BridgeStatus::Waiting), false, None);
    let separator = PredefinedMenuItem::separator();
    let exit_item = MenuItem::new(format!("Exit {APP_NAME}"), true, None);
    let exit_id = exit_item.id().clone();

    let _ = menu.append(&status_item);
    let _ = menu.append(&separator);
    let _ = menu.append(&exit_item);

    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(tooltip(BridgeStatus::Waiting))
        .with_icon(make_dot_icon(status_color(BridgeStatus::Waiting)))
        .build()
        .expect("Failed to create system tray icon");

    let running = Arc::new(AtomicBool::new(true));
    let supervisor_running = Arc::clone(&running);
    let (status_tx, status_rx) = mpsc::channel();

    let supervisor = thread::spawn(move || bridge::supervise(&supervisor_running, &status_tx));

    let menu_rx = MenuEvent::receiver();

    loop {
        pump_win32_messages();

        while let Ok(status) = status_rx.try_recv() {
            let text = tooltip(status);
            status_item.set_text(&text);
            let _ = tray_icon.set_tooltip(Some(&text));
            let _ = tray_icon.set_icon(Some(make_dot_icon(status_color(status))));
        }

        if let Ok(event) = menu_rx.try_recv() {
            if event.id == exit_id {
                running.store(false, Ordering::Relaxed);
                break;
            }
        }

        thread::sleep(Duration::from_millis(25));
    }

    let _ = supervisor.join();
}
