//! The account screen: who's signed in, or Microsoft's device-code sign-in
//! (a code to enter at microsoft.com/link, then the client polls).

use super::*;

const ACCOUNT_BTN_W: f32 = 150.0;
const CODE_SCALE: f32 = 3.0;

/// Where a sign-in started from this screen has got to.
#[derive(Default)]
pub(super) enum SignIn {
    #[default]
    Idle,
    Requesting,
    Code(rustcraft_auth::DeviceCode),
    Failed(String),
    Done(rustcraft_auth::AuthAccount),
}

impl MainMenu {
    pub(super) fn open_account(&mut self, key_bindings: &KeyBindings) {
        self.cancel_sign_in();
        self.set_screen(Screen::Account, key_bindings);
        self.offline_name.set_value(&self.username, f32::MAX, &|_| 0.0);
        self.offline_name.set_focused(false);
        self.offline_name_error = None;
    }

    fn start_sign_in(&mut self) {
        let state = Arc::clone(&self.sign_in);
        let store = Arc::clone(&self.account_store);
        self.run_sign_in(async move {
            rustcraft_auth::device_code_sign_in(crate::net::http::client(), &*store, |code| {
                *state.write() = SignIn::Code(code.clone());
            })
            .await
            .map(Some)
        });
    }

    fn run_sign_in(
        &mut self,
        sign_in: impl Future<Output = Result<Option<rustcraft_auth::AuthAccount>, String>> + Send + 'static,
    ) {
        let state = Arc::clone(&self.sign_in);
        *state.write() = SignIn::Requesting;
        self.focus = None;
        self.sign_in_task = Some(self.rt.spawn(async move {
            *state.write() = match sign_in.await {
                Ok(Some(account)) => SignIn::Done(account),
                Ok(None) => SignIn::Idle,
                Err(reason) => SignIn::Failed(reason),
            };
        }));
    }

    pub(crate) fn forget_account(&self, uuid: &uuid::Uuid) {
        crate::account::forget(&*self.account_store, uuid);
    }

    fn close_account(&mut self, key_bindings: &KeyBindings) {
        self.cancel_sign_in();
        self.set_screen(Screen::Main, key_bindings);
    }

    fn cancel_sign_in(&mut self) {
        if let Some(task) = self.sign_in_task.take() {
            task.abort();
        }
        *self.sign_in.write() = SignIn::Idle;
        self.focus = None;
    }

    pub(super) fn build_account(
        &mut self,
        screen_w: f32,
        screen_h: f32,
        input: &MenuInput,
        text_width_fn: &dyn Fn(&str, f32) -> f32,
        key_bindings: &KeyBindings,
    ) -> MainMenuResult {
        let leave = "Back";
        if input.escape {
            self.close_account(key_bindings);
            return empty_result();
        }
        if matches!(*self.sign_in.read(), SignIn::Done(_)) {
            let SignIn::Done(account) = std::mem::take(&mut *self.sign_in.write()) else {
                unreachable!()
            };
            self.sign_in_task = None;
            self.set_screen(Screen::Main, key_bindings);
            let mut result = empty_result();
            result.action = MenuAction::Account(Some(account));
            return result;
        }

        let editing_nick = self.access_token.is_none() && matches!(*self.sign_in.read(), SignIn::Idle);
        let (lines, code, buttons): (Vec<String>, Option<String>, Vec<&str>) =
            match (&self.access_token, &*self.sign_in.read()) {
                (Some(_), _) => (
                    vec![format!("Signed in as {}", self.username)],
                    None,
                    vec!["Sign Out", "Back"],
                ),
                (None, SignIn::Idle) => (
                    vec!["Sign in with a Microsoft account to join online servers.".into()],
                    None,
                    vec!["Save Nickname", "Sign In", leave],
                ),
                (None, SignIn::Requesting) => {
                    (vec!["Contacting Microsoft...".into()], None, vec!["Cancel"])
                }
                (None, SignIn::Code(code)) => (
                    vec![format!(
                        "Go to {} and enter this code:",
                        code.verification_uri
                    )],
                    Some(code.user_code.clone()),
                    // TODO: Android's clipboard, through JNI; `set_clipboard`
                    // can't copy there yet.
                    if cfg!(target_os = "android") {
                        vec!["Open Link", "Cancel"]
                    } else {
                        vec!["Open Link", "Copy Code", "Cancel"]
                    },
                ),
                (None, SignIn::Failed(reason)) => (
                    vec!["Sign-in failed:".into(), reason.clone()],
                    None,
                    vec!["Try Again", leave],
                ),
                (None, SignIn::Done(_)) => unreachable!("handled above"),
            };

        let gs = self.gui_scale(screen_w, screen_h);
        let fs = common::FONT_SIZE * gs;
        let code_fs = fs * CODE_SCALE;
        let btn_h = common::BTN_H * gs;
        let gap = BTN_GAP * gs;
        let n = buttons.len() as f32;
        // Narrower than usual where the row wouldn't fit the window.
        let btn_w = ((screen_w - (n + 1.0) * gap) / n).min(ACCOUNT_BTN_W * gs);
        let spacing = 8.0 * gs;
        let cx = screen_w / 2.0;
        let code_h = code.as_ref().map_or(0.0, |_| code_fs + spacing);
        let nickname_h = if editing_nick {
            2.0 * (fs + spacing) + FIELD_H * gs + spacing
        } else {
            0.0
        };
        let column_h =
            (fs + spacing) * lines.len() as f32 + code_h + nickname_h + 2.0 * spacing + btn_h;
        let mut y = (screen_h - column_h) / 2.0;

        let mut elements = vec![MenuElement::BlurBackground];
        let mut any_hovered = false;
        for line in lines {
            elements.push(MenuElement::Text {
                x: cx,
                y,
                text: line,
                scale: fs,
                color: WHITE,
                centered: true,
            });
            y += fs + spacing;
        }
        if let Some(code) = code {
            elements.push(MenuElement::Text {
                x: cx,
                y,
                text: code,
                scale: code_fs,
                color: WHITE,
                centered: true,
            });
            y += code_fs + spacing;
        }
        if editing_nick {
            let field_w = (screen_w - 2.0 * gap).min(200.0 * gs);
            let field_x = cx - field_w / 2.0;
            elements.push(MenuElement::Text {
                x: field_x,
                y,
                text: "Offline nickname".into(),
                scale: fs,
                color: WHITE,
                centered: false,
            });
            y += fs + spacing;
            if input.tab && self.focused_field.is_some() {
                self.offline_name.set_focused(false);
                self.focused_field = None;
            }
            let before = self.offline_name.value().to_owned();
            self.text_field(
                &mut elements,
                servers::TextTarget::OfflineName,
                0,
                input,
                field_x,
                y,
                field_w,
                FIELD_H * gs,
                fs,
                gs,
                text_width_fn,
            );
            if self.offline_name.value() != before {
                self.offline_name_error = None;
            }
            y += FIELD_H * gs + spacing;
            elements.push(MenuElement::Text {
                x: cx,
                y,
                text: self.offline_name_error.clone().unwrap_or_else(|| {
                    "1–16 characters: A–Z, 0–9, _".into()
                }),
                scale: fs,
                color: if self.offline_name_error.is_some() {
                    [1.0, 0.4, 0.4, 1.0]
                } else {
                    COL_DIM
                },
                centered: true,
            });
            y += fs + spacing;
        }
        y += 2.0 * spacing;

        self.focus_advance(input);
        let mut ctx = self.make_focus_ctx(input);
        let valid_nick = crate::user::UserData::valid_offline_username(self.offline_name.value());
        let enter_saves = editing_nick && valid_nick && self.focused_field.is_some() && input.enter;
        if editing_nick && self.focused_field.is_some() {
            ctx.activate = false;
        }
        let mut pressed = enter_saves.then_some("Save Nickname");
        let row_x = cx - (n * btn_w + (n - 1.0) * gap) / 2.0;
        for (i, label) in buttons.into_iter().enumerate() {
            let x = row_x + (i as f32) * (btn_w + gap);
            if push_button_f(
                &mut elements,
                &mut ctx,
                &mut any_hovered,
                input.cursor,
                input.clicked,
                x,
                y,
                btn_w,
                btn_h,
                gs,
                label,
                label != "Save Nickname" || valid_nick,
            ) {
                pressed = Some(label);
            }
        }
        self.finish_focus(&ctx);

        let mut action = MenuAction::None;
        match pressed {
            Some("Save Nickname") => {
                let name = self.offline_name.value().to_owned();
                match crate::user::UserData::save_offline_username(&name) {
                    Ok(()) => {
                        action = MenuAction::OfflineUsername(name);
                        self.close_account(key_bindings);
                    }
                    Err(error) => {
                        tracing::warn!("Couldn't save the offline nickname: {error}");
                        self.offline_name_error = Some("Couldn't save nickname".into());
                    }
                }
            }
            Some("Sign In" | "Try Again") => self.start_sign_in(),
            Some("Copy Code") => {
                if let SignIn::Code(code) = &*self.sign_in.read() {
                    common::set_clipboard(&code.user_code);
                }
            }
            Some("Open Link") => {
                if let SignIn::Code(code) = &*self.sign_in.read() {
                    crate::util::open_url(&code.verification_uri);
                }
            }
            Some("Sign Out") => action = MenuAction::Account(None),
            Some("Cancel") => self.cancel_sign_in(),
            Some("Back") => self.close_account(key_bindings),
            _ => {}
        }

        MainMenuResult {
            elements,
            action,
            cursor_pointer: any_hovered,
            clicked_button: (input.clicked && any_hovered) || ctx.fired || enter_saves,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::pipelines::menu_overlay::ICON_USER;

    const W: f32 = 1200.0;
    const H: f32 = 800.0;

    fn text_width(text: &str, scale: f32) -> f32 {
        text.len() as f32 * scale * 0.5
    }

    fn texts(result: &MainMenuResult) -> Vec<&str> {
        result
            .elements
            .iter()
            .filter_map(|e| match e {
                MenuElement::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_person_icon_opens_the_account_screen() {
        let mut key_bindings = KeyBindings::default();
        let mut menu = test_menu("rustcraft-account-icon-test", &mut key_bindings);
        menu.theme = PanoramaTheme::Rustcraft;
        let main = menu.build(W, H, &MenuInput::default(), &mut key_bindings, text_width);
        let icon = main
            .elements
            .iter()
            .find_map(|e| match e {
                MenuElement::Icon { x, y, icon, .. } if *icon == ICON_USER => Some((*x, *y)),
                _ => None,
            })
            .expect("the main screen draws the person icon");
        let click = MenuInput {
            cursor: icon,
            clicked: true,
            ..Default::default()
        };
        menu.build(W, H, &click, &mut key_bindings, text_width);
        let account = menu.build(W, H, &MenuInput::default(), &mut key_bindings, text_width);
        assert!(texts(&account).contains(&"Sign In"));
        assert!(texts(&account).contains(&"Save Nickname"));
        assert!(texts(&account).contains(&"Offline nickname"));
        assert!(texts(&account).contains(&"Back"));
    }

    #[test]
    fn the_account_screen_is_optional_and_can_be_closed() {
        let mut key_bindings = KeyBindings::default();
        let mut menu = test_menu("rustcraft-account-optional-test", &mut key_bindings);
        menu.open_account(&key_bindings);
        let escape = MenuInput {
            escape: true,
            ..Default::default()
        };
        menu.build(W, H, &escape, &mut key_bindings, text_width);
        assert!(matches!(menu.screen, Screen::Main));

        menu.open_account(&key_bindings);
        let account = menu.build(W, H, &MenuInput::default(), &mut key_bindings, text_width);
        assert!(texts(&account).contains(&"Sign In"));
        assert!(texts(&account).contains(&"Back"));

        menu.set_account("Tester".into(), Some("token".into()));
        let signed_in = menu.build(W, H, &MenuInput::default(), &mut key_bindings, text_width);
        assert!(texts(&signed_in).contains(&"Signed in as Tester"));
        assert!(texts(&signed_in).contains(&"Sign Out"));
        assert!(!texts(&signed_in).contains(&"Save Nickname"));

        menu.set_account("Tester".into(), None);
        assert!(matches!(menu.screen, Screen::Account));
    }
}
