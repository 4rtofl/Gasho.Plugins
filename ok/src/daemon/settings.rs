// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Below the settings of OK, once for each working server: how many prompts sent after the suggestions it keeps
//! (history.rs), and the button that removes them, which asks first.

use gasho_plugin::PluginError;
use gasho_plugin::reads::{Reads, Watch};
use gasho_plugin::tree::{Confirmation, NodeRef, Tree, UiEvent};
use gasho_plugin::view::{Context, Screen, View, ViewContext};

use crate::history;

const CLEAR: &str = "clear-history";

gasho_plugin::part_static! {
    /// How many examples there are: counted when the settings open.
    static COUNT: Reads<(), usize> = Reads::new(count);
}

async fn count((): (), _fresh: bool) -> Result<usize, PluginError> {
    let read = history::read().map_err(|e| PluginError::internal(format!("could not read the history: {e}")))?;
    Ok(read.examples.len())
}

/// 1000 → "1,000".
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub struct Settings {
    context: Context,
    count: Watch<(), usize>,
}

impl View for Settings {
    fn new(instance: String, context: Context) -> Self {
        Self {
            count: COUNT.with(|c| c.watch(&instance, &context, ())),
            context,
        }
    }

    fn update(&self, _before: &ViewContext) {
        self.count.update(&self.context, ());
    }

    fn render<'t>(&self, t: &'t Tree) -> NodeRef<'t> {
        let latest = self.count.latest();
        let mut parts = vec![t.text("送った指示の記録").strong()];
        parts.extend(latest.status(t));
        if let Some(&n) = latest.value.as_deref() {
            let kept = match n {
                0 => "記録はありません".into(),
                n => format!("{} 件", grouped(n)),
            };
            let confirm = Confirmation::new(format!("{} 件の記録を消します。", grouped(n))).button("消す");
            let clear = t.button("記録を消す", CLEAR).confirm(confirm);
            parts.push(t.row([
                t.text(format!("{kept}（{} 件まで）", grouped(history::MAX))),
                if n == 0 { clear.disabled() } else { clear },
            ]));
        }
        let about = "この working server の、プラグインのフォルダーに残す。新しいほうから決まった件数まで残し、gasho-hub やほかの機械には送らない。";
        parts.push(t.text(about).small().muted());
        t.column(parts)
    }

    async fn handle(&self, event: UiEvent, _screen: Screen) -> Result<(), PluginError> {
        if event.action == CLEAR {
            history::clear().map_err(|e| PluginError::internal(format!("could not remove the history: {e}")))?;
            self.count.reload();
        }
        Ok(())
    }
}
