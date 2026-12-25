// SPDX-License-Identifier: AGPL-3.0-or-later
//! The desk: the ground behind every window, and the dock with the person's spot in it.
//!
//! It is a Kotton app like any other. `tokens` names every colour and length once, `view`
//! turns them into the two pages it draws, `switch` holds the one control, and `app` hands
//! them to the contract. All but `app` are plain functions, which kuid's tests draw too.

pub mod switch;
pub mod tokens;
pub mod view;

#[cfg(target_family = "wasm")]
mod app;
#[cfg(test)]
mod tests;
