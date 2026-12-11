//! Windows notification-area owner for the dictation process.
//! The eframe/window event loop owns the icon; no service or polling thread.
use eframe::egui;
use std::sync::mpsc::{self, Receiver};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Open,
    Exit,
}

pub struct Tray {
    _icon: TrayIcon,
    actions: Receiver<Action>,
}

impl Tray {
    pub fn new(ctx: &egui::Context) -> Result<Self, Box<dyn std::error::Error>> {
        let menu = Menu::new();
        let show = MenuItem::new("Открыть Iris Live STT", true, None);
        let exit = MenuItem::new("Выход", true, None);
        menu.append(&show)?;
        menu.append(&exit)?;
        let show_id = show.id().clone();
        let exit_id = exit.id().clone();
        let (sender, actions) = mpsc::channel();

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Iris Live STT · Ctrl+Alt+Space")
            .with_icon(microphone_icon()?)
            .build()?;
        let icon_id = icon.id().clone();

        let icon_sender = sender.clone();
        let repaint = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let open = matches!(
                &event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if event.id() == &icon_id && open {
                let _ = icon_sender.send(Action::Open);
                repaint.request_repaint();
            }
        }));
        let repaint = ctx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = if event.id == show_id {
                Some(Action::Open)
            } else if event.id == exit_id {
                Some(Action::Exit)
            } else {
                None
            };
            if let Some(action) = action {
                let _ = sender.send(action);
                repaint.request_repaint();
            }
        }));
        Ok(Self {
            _icon: icon,
            actions,
        })
    }

    pub fn pending(&self) -> Vec<Action> {
        self.actions.try_iter().collect()
    }
}

/// A recognizable microphone, drawn once to avoid external icons or assets.
fn microphone_icon() -> Result<Icon, tray_icon::BadIcon> {
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32_i32 {
        for x in 0..32_i32 {
            let dx = x - 16;
            let dy = y - 16;
            let circle = dx * dx + dy * dy <= 15 * 15;
            let capsule = dx.abs() <= 4 && (-10..=3).contains(&dy);
            let lower_ring = (dx * dx + (dy - 1) * (dy - 1)) <= 9 * 9
                && (dx * dx + (dy - 1) * (dy - 1)) >= 7 * 7
                && (2..=8).contains(&dy);
            let stem = dx.abs() <= 1 && (9..=12).contains(&dy);
            let foot = dx.abs() <= 5 && (12..=13).contains(&dy);
            let pixel = if !circle {
                [0, 0, 0, 0]
            } else if capsule || lower_ring || stem || foot {
                [255, 255, 255, 255]
            } else {
                [33, 113, 141, 255]
            };
            rgba.extend(pixel);
        }
    }
    Icon::from_rgba(rgba, 32, 32)
}
