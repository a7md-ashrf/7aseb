use serde::{Deserialize, Serialize};

use crate::domain::errors::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Admin,
    Cashier,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::Cashier => "cashier",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "admin" => Role::Admin,
            _ => Role::Cashier,
        }
    }

    pub fn is_admin(self) -> bool {
        matches!(self, Role::Admin)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub is_active: bool,
    pub must_change_password: bool,
    pub created_at: i64,
    pub last_login_at: Option<i64>,
    pub locked_until: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor {
    pub user_id: i64,
    pub role: Role,
    pub shift_id: Option<i64>,
}

impl Actor {
    pub fn new(user_id: i64, role: Role, shift_id: Option<i64>) -> Self {
        Self {
            user_id,
            role,
            shift_id,
        }
    }

    pub fn require_admin(&self) -> AppResult<()> {
        if self.role.is_admin() {
            Ok(())
        } else {
            Err(AppError::new("error.forbidden"))
        }
    }

    pub fn require_shift(&self) -> AppResult<i64> {
        self.shift_id
            .ok_or_else(|| AppError::new("error.no_active_shift"))
    }
}

/// The signed-in user plus their open shift.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub user: User,
    pub shift: Option<crate::domain::shift::Shift>,
}

pub fn validate_username(input: &str) -> AppResult<String> {
    let username = input.trim().to_ascii_lowercase();
    if username.len() < 3 || username.len() > 32 {
        return Err(AppError::new("error.username_length"));
    }
    if !username.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        return Err(AppError::new("error.username_chars"));
    }
    if !username.chars().any(|c| c.is_ascii_lowercase()) {
        return Err(AppError::new("error.username_letter"));
    }
    Ok(username)
}

pub fn validate_display_name(input: &str) -> AppResult<String> {
    let name = input.trim().to_string();
    let count = name.chars().count();
    if count == 0 || count > 80 {
        return Err(AppError::new("error.display_name"));
    }
    Ok(name)
}

pub fn validate_password(input: &str) -> AppResult<()> {
    let count = input.chars().count();
    if count < 8 {
        return Err(AppError::new("error.password_short"));
    }
    if count > 128 {
        return Err(AppError::new("error.password_long"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_usernames() {
        assert_eq!(validate_username(" Ahmed_ ").unwrap(), "ahmed_");
        assert!(validate_username("ab").is_err());
        assert!(validate_username("Ahmed").is_ok()); // normalized to lowercase
        assert!(validate_username("___").is_err());
        assert!(validate_username("ah med").is_err());
        assert!(validate_username("ahmed_1").is_err());
        assert!(validate_username("أحمد").is_err());
        assert!(validate_username(&"a".repeat(33)).is_err());
    }

    #[test]
    fn validates_display_and_password() {
        assert!(validate_display_name("أحمد أشرف").is_ok());
        assert!(validate_display_name("   ").is_err());
        assert!(validate_password("12345678").is_ok());
        assert!(validate_password("1234567").is_err());
    }
}
