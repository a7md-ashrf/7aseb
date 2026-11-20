use serde::{Deserialize, Serialize};

use crate::domain::money::Money;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub normalized_name: String,
    pub is_active: bool,
    pub product_count: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Product {
    pub id: i64,
    pub sku: String,
    pub barcode: Option<String>,
    pub name: String,
    pub description: String,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub unit: String,
    pub price_minor: i64,
    pub discount_price_minor: Option<i64>,
    pub cost_minor: i64,
    pub stock_qty: i64,
    pub reorder_level: i64,
    pub is_active: bool,
    pub has_image: bool,
    pub image_data_url: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Product {
    pub fn effective_price_minor(&self) -> i64 {
        self.discount_price_minor.unwrap_or(self.price_minor)
    }

    pub fn effective_price(&self) -> Money {
        Money(self.effective_price_minor())
    }

    pub fn discount_per_unit_minor(&self) -> i64 {
        (self.price_minor - self.effective_price_minor()).max(0)
    }

    pub fn is_low_stock(&self) -> bool {
        self.is_active && self.stock_qty <= self.reorder_level
    }

    pub fn is_out_of_stock(&self) -> bool {
        self.stock_qty <= 0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProductImage {
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Validated input for creating a product.
#[derive(Debug, Clone, PartialEq)]
pub struct NewProduct {
    pub sku: Option<String>,
    pub barcode: Option<String>,
    pub name: String,
    pub description: String,
    pub category_id: Option<i64>,
    pub unit: String,
    pub price_minor: i64,
    pub discount_price_minor: Option<i64>,
    pub cost_minor: i64,
    pub initial_stock: i64,
    pub reorder_level: i64,
    pub is_active: bool,
}

/// Input for editing a product. Stock is changed through inventory services.
#[derive(Debug, Clone, PartialEq)]
pub struct ProductEdit {
    pub sku: String,
    pub barcode: Option<String>,
    pub name: String,
    pub description: String,
    pub category_id: Option<i64>,
    pub unit: String,
    pub price_minor: i64,
    pub discount_price_minor: Option<i64>,
    pub cost_minor: i64,
    pub reorder_level: i64,
    pub is_active: bool,
}

fn clean_optional(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

impl NewProduct {
    pub fn validate(self) -> Result<Self, crate::domain::errors::AppError> {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return Err(crate::domain::errors::AppError::new("error.product_name"));
        }
        if self.price_minor <= 0 {
            return Err(crate::domain::errors::AppError::new("error.price_positive"));
        }
        if let Some(discount) = self.discount_price_minor {
            if discount <= 0 || discount >= self.price_minor {
                return Err(crate::domain::errors::AppError::new(
                    "error.discount_invalid",
                ));
            }
        }
        if self.cost_minor < 0 || self.initial_stock < 0 || self.reorder_level < 0 {
            return Err(crate::domain::errors::AppError::new("error.negative_value"));
        }
        Ok(Self {
            sku: clean_optional(self.sku.as_deref().unwrap_or("")),
            barcode: clean_optional(self.barcode.as_deref().unwrap_or("")),
            name,
            description: self.description.trim().to_string(),
            category_id: self.category_id,
            unit: if self.unit.trim().is_empty() {
                "قطعة".to_string()
            } else {
                self.unit.trim().to_string()
            },
            price_minor: self.price_minor,
            discount_price_minor: self.discount_price_minor,
            cost_minor: self.cost_minor,
            initial_stock: self.initial_stock,
            reorder_level: self.reorder_level,
            is_active: self.is_active,
        })
    }
}

impl ProductEdit {
    pub fn validate(self) -> Result<Self, crate::domain::errors::AppError> {
        let name = self.name.trim().to_string();
        let sku = self.sku.trim().to_string();
        if name.is_empty() {
            return Err(crate::domain::errors::AppError::new("error.product_name"));
        }
        if sku.is_empty() {
            return Err(crate::domain::errors::AppError::new("error.sku_required"));
        }
        if self.price_minor <= 0 {
            return Err(crate::domain::errors::AppError::new("error.price_positive"));
        }
        if let Some(discount) = self.discount_price_minor {
            if discount <= 0 || discount >= self.price_minor {
                return Err(crate::domain::errors::AppError::new(
                    "error.discount_invalid",
                ));
            }
        }
        if self.cost_minor < 0 || self.reorder_level < 0 {
            return Err(crate::domain::errors::AppError::new("error.negative_value"));
        }
        Ok(Self {
            sku,
            barcode: clean_optional(self.barcode.as_deref().unwrap_or("")),
            name,
            description: self.description.trim().to_string(),
            category_id: self.category_id,
            unit: if self.unit.trim().is_empty() {
                "قطعة".to_string()
            } else {
                self.unit.trim().to_string()
            },
            price_minor: self.price_minor,
            discount_price_minor: self.discount_price_minor,
            cost_minor: self.cost_minor,
            reorder_level: self.reorder_level,
            is_active: self.is_active,
        })
    }
}
