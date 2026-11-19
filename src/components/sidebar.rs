// src/components/sidebar.rs

use dioxus::prelude::*;

const HEADER_SVG: Asset = asset!("/assets/header.svg");

#[component]
pub fn Sidebar() -> Element {
    rsx! {
      // We can create elements inside the rsx macro with the element name followed by a block of attributes and children.
      div {
        // After all attributes are defined, we can define child elements and components
        img { src: HEADER_SVG }
        img { src: HEADER_SVG }
        img { src: HEADER_SVG }
        img { src: HEADER_SVG }
      }
    }
}