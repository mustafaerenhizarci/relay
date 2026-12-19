mod apps;
mod audio;
mod input;
mod keys;
mod launcher;
mod media;
mod mixer;
mod nowplaying;
mod permissions;
mod power;
mod screen;

use crate::{
    AppActionKind, AppInfo, Button, ButtonAction, Capture, DisplayInfo, InstalledApp, KeyTarget,
    MediaAction, MixerState, Modifiers, NowPlaying, Platform, PowerAction,
};

pub struct MacPlatform {
    input: input::Input,
    now_playing: nowplaying::Reader,
}

impl MacPlatform {
    pub fn new() -> Self {
        Self {
            input: input::Input::new(),
            now_playing: nowplaying::Reader::new(),
        }
    }
}

impl Platform for MacPlatform {
    fn move_pointer(&self, dx: f64, dy: f64) {
        self.input.move_pointer(dx, dy);
    }
    fn button(&self, button: Button, action: ButtonAction) {
        self.input.button(button, action);
    }
    fn release_buttons(&self) {
        self.input.release_buttons();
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
        (
            audio::volume().unwrap_or(0.0),
            audio::muted().unwrap_or(false),
        )
    }
    fn set_volume(&self, level: f32) {
        audio::set_volume(level.clamp(0.0, 1.0));
    }
    fn set_muted(&self, muted: bool) {
        audio::set_muted(muted);
    }
    fn has_input_permission(&self) -> bool {
        permissions::is_trusted()
    }
    fn request_input_permission(&self) {
        permissions::prompt();
    }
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
        media::press(action);
    }
    fn power(&self, action: PowerAction) -> Result<(), String> {
        if action == PowerAction::Lock {
            // The system shortcut for "Lock Screen".
            self.input.key(
                KeyTarget::Char('q'),
                Modifiers(Modifiers::CTRL | Modifiers::META),
            );
            return Ok(());
        }
        power::power(action)
    }
    fn installed_apps(&self) -> Vec<InstalledApp> {
        launcher::installed()
    }
    fn installed_icon(&self, id: &str) -> Option<Vec<u8>> {
        launcher::icon(id)
    }
    fn launch(&self, id: &str) -> Result<(), String> {
        launcher::launch(id)
    }
    fn screens(&self) -> Vec<DisplayInfo> {
        apps::displays()
    }
    fn has_screen_permission(&self) -> bool {
        permissions::can_capture_screen()
    }
    fn request_screen_permission(&self) {
        permissions::request_screen_capture();
    }
    fn start_capture(
        &self,
        display_id: &str,
        max_width: u32,
        fps: u32,
    ) -> Result<Box<dyn Capture>, String> {
        let id = display_id
            .parse()
            .unwrap_or_else(|_| core_graphics::display::CGDisplay::main().id);
        screen::start(id, max_width, fps)
    }
    fn pointer_to(&self, x: f64, y: f64) {
        self.input.move_to(x, y);
    }
    fn now_playing(&self) -> Option<NowPlaying> {
        self.now_playing.get()
    }
    fn mixer(&self) -> MixerState {
        mixer::list()
    }
    fn set_app_volume(&self, id: &str, level: f32, muted: bool) -> Result<(), String> {
        mixer::set(id, level, muted)
    }
    fn mixer_icon(&self, id: &str) -> Option<Vec<u8>> {
        apps::icon(id)
    }
}
