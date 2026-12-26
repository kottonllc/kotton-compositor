// SPDX-License-Identifier: AGPL-3.0-or-later
//! The desk: the ground behind every window, and the dock with Files and the person's spot in it.
//!
//! It is a Kotton app like any other. `tokens` names every colour and length once, `view`
//! turns them into the two pages it draws, `dock` holds what a click on the dock does, and `app`
//! hands them to the contract. All but `app` are plain functions, which kuid's tests draw too.

pub mod dock;
pub mod tokens;
pub mod view;

#[cfg(target_family = "wasm")]
mod app;
#[cfg(test)]
mod tests;
