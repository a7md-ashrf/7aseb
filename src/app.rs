use dioxus::prelude::*;

use crate::domain::errors::AppError;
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
    Info,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub kind: ToastKind,
    pub key: String,
    pub detail: Option<String>,
}

/// Long-lived reactive application state shared through context.
#[derive(Clone, Copy)]
pub struct AppState {
    pub has_users: Signal<bool>,
    pub settings: Signal<Settings>,
    pub language: Signal<Language>,
    pub session: Signal<Option<Session>>,
    pub pending_user: Signal<Option<User>>,
    pub locked: Signal<bool>,
    pub toast: Signal<Option<Toast>>,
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
            settings: Signal::new(startup.settings.clone()),
            language: Signal::new(language),
            session: Signal::new(None),
            pending_user: Signal::new(None),
            locked: Signal::new(false),
            toast: Signal::new(None),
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

    pub fn actor(&self) -> Option<Actor> {
        self.session.read().as_ref().map(|session| {
            Actor::new(
                session.user.id,
                session.user.role,
                session.shift.as_ref().map(|shift| shift.id),
            )
        })
    }

    pub fn is_admin(&self) -> bool {
        self.session
            .read()
            .as_ref()
            .map(|s| s.user.role.is_admin())
            .unwrap_or(false)
    }

    pub fn touch(&mut self) {
        self.last_activity.set(now_ms());
    }

    pub fn ok(&mut self, key: &str) {
        self.toast.set(Some(Toast {
            kind: ToastKind::Success,
            key: key.to_string(),
            detail: None,
        }));
    }

    pub fn info(&mut self, key: &str) {
        self.toast.set(Some(Toast {
            kind: ToastKind::Info,
            key: key.to_string(),
            detail: None,
        }));
    }

    pub fn fail(&mut self, key: &str) {
        self.toast.set(Some(Toast {
            kind: ToastKind::Error,
            key: key.to_string(),
            detail: None,
        }));
    }

    pub fn fail_error(&mut self, error: &AppError) {
        self.toast.set(Some(Toast {
            kind: ToastKind::Error,
            key: error.key.clone(),
            detail: error.detail.clone(),
        }));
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

    pub fn sign_out(&mut self) {
        let session = self.session.read().clone();
        if let Some(session) = session {
            if let Some(shift) = &session.shift {
                let _ = auth::close_current_shift(
                    &services().db,
                    &session.user,
                    shift.id,
                    None,
                    None,
                    END_REASON_LOGOUT,
                );
            }
        }
        self.session.set(None);
        self.locked.set(false);
        self.cart.set(Cart::default());
        self.held_sales.set(Vec::new());
    }
}
