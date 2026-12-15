mod apps;
mod audio;
mod input;
mod keys;

use crate::{
    AppActionKind, AppInfo, Button, ButtonAction, DisplayInfo, KeyTarget, MediaAction, Modifiers,
    Platform,
};

pub struct WinPlatform {
    input: input::Input,
}

impl WinPlatform {
    pub fn new() -> Self {
        Self {
            input: input::Input::new(),
        }
    }
}

impl Platform for WinPlatform {
    fn move_pointer(&self, dx: f64, dy: f64) {
        self.input.move_pointer(dx, dy);
    }
    fn button(&self, button: Button, action: ButtonAction) {
        self.input.button(button, action);
    }
    fn scroll(&self, dx: f64, dy: f64) {
        self.input.scroll(dx, dy);
    }
    fn type_text(&self, text: &str) {
        self.input.type_text(text);
    }
    fn key(&self, key: KeyTarget, mods: Modifiers) {
        self.input.key(key, mods);
    }
    fn volume(&self) -> (f32, bool) {
        audio::get().unwrap_or((0.0, false))
    }
    fn set_volume(&self, level: f32) {
        audio::set_volume(level.clamp(0.0, 1.0));
    }
    fn set_muted(&self, muted: bool) {
        audio::set_muted(muted);
    }
    fn has_input_permission(&self) -> bool {
        true
    }
    fn request_input_permission(&self) {}
    fn list_apps(&self) -> Vec<AppInfo> {
        apps::list()
    }
    fn app_icon(&self, id: &str) -> Option<Vec<u8>> {
        apps::icon(id)
    }
    fn app_action(&self, id: &str, action: AppActionKind) -> Result<(), String> {
        apps::action(id, action)
    }
    fn displays(&self) -> Vec<DisplayInfo> {
        apps::displays()
    }
    fn media(&self, action: MediaAction) {
        apps::media(action);
    }
}
