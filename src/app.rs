use dioxus::prelude::*;

use crate::domain::errors::{AppError, AppResult};
use crate::domain::sale::Cart;
use crate::domain::settings::Settings;
use crate::domain::shift::END_REASON_LOGOUT;
use crate::domain::user::{Actor, Session, User};
use crate::i18n::{t, Language};
use crate::platform::clock::now_ms;
use crate::services::{auth, services, settings as settings_service};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    /// Monotonic id so a repeated identical toast gets its own dismiss timer.
    pub id: u64,
    pub kind: ToastKind,
    pub key: String,
    pub detail: Option<String>,
}

/// Long-lived reactive application state shared through context.
#[derive(Clone, Copy)]
pub struct AppState {
    pub has_users: Signal<bool>,
    pub role_review_pending: Signal<bool>,
    pub treasury_initialized: Signal<bool>,
    pub settings: Signal<Settings>,
    pub language: Signal<Language>,
    pub session: Signal<Option<Session>>,
    pub pending_user: Signal<Option<User>>,
    pub locked: Signal<bool>,
    pub restart_required: Signal<bool>,
    pub toast: Signal<Option<Toast>>,
    toast_seq: Signal<u64>,
    pub last_activity: Signal<i64>,
    pub cart: Signal<Cart>,
    pub held_sales: Signal<Vec<Cart>>,
}

impl AppState {
    pub fn new() -> Self {
        let startup = &services().startup;
        let language = Language::from_code(&startup.settings.language);
        Self {
            has_users: Signal::new(startup.has_users),
            role_review_pending: Signal::new(startup.role_review_pending),
            treasury_initialized: Signal::new(startup.treasury_initialized),
            settings: Signal::new(startup.settings.clone()),
            language: Signal::new(language),
            session: Signal::new(None),
            pending_user: Signal::new(None),
            locked: Signal::new(false),
            restart_required: Signal::new(false),
            toast: Signal::new(None),
            toast_seq: Signal::new(0),
            last_activity: Signal::new(now_ms()),
            cart: Signal::new(Cart::default()),
            held_sales: Signal::new(Vec::new()),
        }
    }

    /// Build an `AppState` for `VirtualDom` component tests without touching
    /// the global `Services` singleton (which panics when uninitialized).
    #[cfg(test)]
    pub fn new_for_test(settings: Settings, has_users: bool) -> Self {
        let language = Language::from_code(&settings.language);
        Self {
            has_users: Signal::new(has_users),
            role_review_pending: Signal::new(false),
            treasury_initialized: Signal::new(true),
            settings: Signal::new(settings),
            language: Signal::new(language),
            session: Signal::new(None),
            pending_user: Signal::new(None),
            locked: Signal::new(false),
            restart_required: Signal::new(false),
            toast: Signal::new(None),
            toast_seq: Signal::new(0),
            last_activity: Signal::new(now_ms()),
            cart: Signal::new(Cart::default()),
            held_sales: Signal::new(Vec::new()),
        }
    }

    pub fn lang(&self) -> Language {
        (self.language)()
    }

    pub fn tr(&self, key: &str) -> String {
        t(self.lang(), key)
    }

    pub fn user(&self) -> Option<User> {
        self.session.read().as_ref().map(|s| s.user.clone())
    }

    pub fn is_admin(&self) -> bool {
        self.user().is_some_and(|user| user.role.is_admin())
    }

    pub fn actor(&self) -> Option<Actor> {
        self.session.read().as_ref().map(|session| {
            Actor::new(
                session.user.id,
                session.shift.as_ref().map(|shift| shift.id),
            )
        })
    }

    pub fn touch(&mut self) {
        self.last_activity.set(now_ms());
    }

    /// Lock the screen and record a `"lock"` auth event for the signed-in user.
    pub fn lock_screen(&mut self) {
        self.locked.set(true);
        self.touch();
        if let Some(user) = self.user() {
            let _ = auth::lock(&services().db, user.id);
        }
    }

    /// Clear in-memory session state without touching the database.
    pub fn clear_session(&mut self) {
        self.session.set(None);
        self.pending_user.set(None);
        self.locked.set(false);
        self.cart.set(Cart::default());
        self.held_sales.set(Vec::new());
    }

    fn push_toast(&mut self, kind: ToastKind, key: String, detail: Option<String>) {
        let id = (self.toast_seq)() + 1;
        self.toast_seq.set(id);
        self.toast.set(Some(Toast {
            id,
            kind,
            key,
            detail,
        }));
    }

    pub fn ok(&mut self, key: &str) {
        self.push_toast(ToastKind::Success, key.to_string(), None);
    }

    pub fn fail(&mut self, key: &str) {
        self.push_toast(ToastKind::Error, key.to_string(), None);
    }

    pub fn fail_error(&mut self, error: &AppError) {
        self.push_toast(ToastKind::Error, error.key.clone(), error.detail.clone());
    }

    pub fn reload_settings(&mut self) {
        if let Ok(settings) = services().settings() {
            self.settings.set(settings);
        }
    }

    pub fn set_language(&mut self, language: Language) {
        let actor = self.actor();
        match settings_service::set_language(&services().db, actor.as_ref(), language.code()) {
            Ok(()) => {
                self.language.set(language);
                self.settings.with_mut(|settings| {
                    settings.language = language.code().to_string();
                });
            }
            Err(error) => self.fail_error(&error),
        }
    }

    pub fn sign_out(&mut self) -> AppResult<()> {
        let session = self.session.read().clone();
        if let Some(session) = session {
            if let Some(shift) = &session.shift {
                auth::close_current_shift(
                    &services().db,
                    &session.user,
                    shift.id,
                    None,
                    None,
                    END_REASON_LOGOUT,
                )?;
            }
        }
        self.clear_session();
        Ok(())
    }
}
