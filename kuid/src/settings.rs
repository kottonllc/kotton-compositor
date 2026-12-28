// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The look of a settings card**: a gray ground, and on it boxes that are lighter than it in both
//! themes, each a list of rows with a thin rule between them.
//!
//! A row that only says something is in the words' own colours. One that opens in place has a
//! chevron, which turns, and what it says is a `.more` under it. What a row does when it is clicked is
//! its card's.

/// The style, in the terms of `ui/tokens.css`. `.settings` is the card, `.top` its first line with
/// `.title` and `.done`, `.box` a group of rows, and `.row` one of them, with its words in `.what`
/// and what it says in `.value`.
pub(crate) const SETTINGS_STYLE: &str = "
.settings { box-sizing: border-box; width: 420px; max-width: 100%;
  padding: var(--space-4) var(--space-4) var(--space-5);
  background: var(--settings-ground); border: var(--border-hairline) solid var(--settings-edge);
  border-radius: var(--radius-lg); box-shadow: var(--door-shadow); color: var(--door-text);
  font-size: var(--text-body); line-height: var(--leading-body); }
.top { display: flex; align-items: center; gap: var(--space-3);
  padding: 0 var(--space-2); margin-bottom: var(--space-3); min-height: var(--space-10); }
.title { display: flex; align-items: center; gap: var(--space-2); min-width: 0;
  margin-left: calc(-1 * var(--space-1)); padding: 0 var(--space-1);
  border-radius: var(--radius-sm); font-size: var(--settings-title);
  font-weight: var(--weight-semibold); line-height: var(--leading-heading); }
.title span { min-width: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
.pencil { flex: none; width: 14px; height: 14px; opacity: 0.6; }
.done { flex: none; margin-left: auto; padding: var(--space-1) var(--space-2);
  margin-right: calc(-1 * var(--space-2)); border-radius: var(--radius-sm);
  color: var(--door-primary); font-weight: var(--weight-semibold); }
.box { padding: 0 var(--space-4); border-radius: var(--radius-md);
  background: var(--settings-box); }
.box + .box { margin-top: var(--space-5); }
.row { padding: var(--space-3) 0; }
.row + .row { border-top: var(--border-hairline) solid var(--settings-rule); }
.line-of { display: flex; align-items: center; gap: var(--space-3);
  margin: 0 calc(-1 * var(--space-2)); padding: 0 var(--space-2);
  border-radius: var(--radius-sm); }
.what { flex: 1; min-width: 0; }
.value { color: var(--door-text-quiet); }
.chevron { flex: none; box-sizing: border-box; width: 7px; height: 7px;
  margin-right: var(--space-1);
  border-top: 1.5px solid var(--door-text-quiet); border-right: 1.5px solid var(--door-text-quiet);
  transform: rotate(45deg); }
.open .chevron { transform: rotate(135deg); }
.more { margin-top: var(--space-1); color: var(--door-text-quiet);
  font-size: var(--text-footnote); line-height: var(--leading-footnote); }
.ring { box-shadow: var(--settings-focus); }
.box .ring { box-shadow: 0 0 0 2px var(--door-primary); }
";
