//! A centered yes/no sheet that runs one action on confirm, like KOReader's `ConfirmBox` ("Clear history of deleted
//! files?", "Move book metadata to your preferred location?", "Would you like to open the last document: …?").
use primitive_app::{Change, HEIGHT, WIDTH};
use primitive_ui::{Canvas, Input, Rect, Sheet, SheetAction};

use super::{Action, Reader};

/// The texts are already in the interface language.
pub(super) struct ConfirmPrompt {
    pub(super) title: String,
    pub(super) body: String,
    pub(super) confirm: String,
    pub(super) action: Action,
}

impl ConfirmPrompt {
    fn sheet(&self) -> Sheet<'_> {
        Sheet::centered(
            Rect::new(0, 0, WIDTH as i32, HEIGHT as i32),
            &self.title,
            &self.body,
            &self.confirm,
        )
    }
}

impl Reader {
    /// Ask before running `action`; the texts are English and translated here.
    pub(super) fn ask_confirmation(
        &mut self,
        title: &str,
        body: String,
        confirm: &str,
        action: Action,
    ) {
        let language = self.controls.interface_language;
        self.confirm_prompt = Some(ConfirmPrompt {
            title: language.confirm_prompt_text(title).to_owned(),
            body,
            confirm: language.confirm_prompt_text(confirm).to_owned(),
            action,
        });
    }

    pub(super) fn draw_confirm_prompt(&self, canvas: &mut Canvas) {
        let Some(prompt) = &self.confirm_prompt else {
            return;
        };
        let sheet = prompt.sheet();
        sheet.draw(canvas, None);
        canvas.button(
            sheet.button(SheetAction::Cancel),
            self.controls
                .interface_language
                .confirm_prompt_text("Cancel"),
            false,
            false,
        );
    }

    pub(super) fn confirm_prompt_input(&mut self, input: Input) -> Option<Change> {
        let prompt = self.confirm_prompt.as_ref()?;
        let confirm = match input {
            Input::Sleep | Input::Wake => return None,
            Input::PageBack => false,
            Input::Tap(x, y) => match prompt.sheet().hit(x, y) {
                Some(SheetAction::Cancel) => false,
                Some(SheetAction::Confirm) => true,
                None => return Some(Change::None),
            },
            _ => return Some(Change::None),
        };
        let prompt = self.confirm_prompt.take()?;
        if confirm && let Err(error) = self.activate(prompt.action) {
            return Some(self.report(error));
        }
        Some(Change::Partial)
    }

    /// The confirmation's button, for tests.
    #[cfg(test)]
    pub(super) fn confirm_prompt_button(&self) -> Option<Rect> {
        Some(
            self.confirm_prompt
                .as_ref()?
                .sheet()
                .button(SheetAction::Confirm),
        )
    }
}
