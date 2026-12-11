//! Safe UI Automation editor adapter. Never touches the clipboard or
//! injects into a password box; OS COM and keyboard FFI stay inside the crate.
use uiautomation::{UIAutomation, UIElement, types::ControlType};

#[derive(Clone)]
pub struct EditorTarget {
    automation: UIAutomation,
    element: UIElement,
}

impl EditorTarget {
    pub fn capture() -> Result<Self, String> {
        let automation = UIAutomation::new()
            .or_else(|_| UIAutomation::new_direct())
            .map_err(|error| error.to_string())?;
        let element = automation
            .get_focused_element()
            .map_err(|error| error.to_string())?;
        let kind = element
            .get_control_type()
            .map_err(|error| error.to_string())?;
        let acceptable = matches!(kind, ControlType::Edit | ControlType::Document)
            || (kind == ControlType::Custom
                && element
                    .is_keyboard_focusable()
                    .map_err(|error| error.to_string())?
                && element
                    .is_content_element()
                    .map_err(|error| error.to_string())?);
        if !acceptable || !element.is_enabled().map_err(|error| error.to_string())? {
            return Err("Select an editable text field before using the hotkey".into());
        }
        if element.is_password().map_err(|error| error.to_string())? {
            return Err("Dictation into password fields is disabled".into());
        }
        if element
            .get_process_id()
            .map_err(|error| error.to_string())?
            == std::process::id()
        {
            return Err("Select a text field in another app before dictation".into());
        }
        Ok(Self {
            automation,
            element,
        })
    }

    pub fn is_same_editor(&self, other: &Self) -> Result<bool, String> {
        self.automation
            .compare_elements(&self.element, &other.element)
            .map_err(|error| error.to_string())
    }

    pub fn can_write(&self) -> Result<bool, String> {
        if self
            .element
            .is_password()
            .map_err(|error| error.to_string())?
            || !self
                .element
                .is_enabled()
                .map_err(|error| error.to_string())?
        {
            return Err("Target editor is protected or disabled".into());
        }
        let focused = self
            .automation
            .get_focused_element()
            .map_err(|error| error.to_string())?;
        let same = self
            .automation
            .compare_elements(&self.element, &focused)
            .map_err(|error| error.to_string())?;
        if !same {
            if focused
                .get_process_id()
                .map_err(|error| error.to_string())?
                != std::process::id()
            {
                return Err(
                    "Target editor changed; dictation paused to prevent wrong-field input".into(),
                );
            }
            // A click on our voice palette may briefly focus its own buttons;
            // immediately restore the original editor before sending any text.
            self.element
                .set_focus()
                .map_err(|error| error.to_string())?;
        }
        Ok(true)
    }

    pub fn send(&self, text: &str) -> Result<(), String> {
        if text.is_empty() {
            return Ok(());
        }
        if !self.can_write()? {
            return Err("Target editor is not ready for input".into());
        }
        // UI Automation's literal-text method uses keyboard input, not
        // clipboard replacement or repeated partial ASR hypotheses.
        self.element
            .send_text(text, 0)
            .map_err(|error| error.to_string())
    }
}

#[derive(Default)]
pub struct TextCursor {
    committed: String,
    generation: u64,
}

impl TextCursor {
    pub fn begin(&mut self, committed: &str, generation: u64) {
        committed.clone_into(&mut self.committed);
        self.generation = generation;
    }

    /// Only appended finalized words are eligible for insertion. Interim text
    /// is displayed in the palette, but never repeatedly pasted into the editor.
    pub fn pending<'a>(&self, committed: &'a str, generation: u64) -> Result<&'a str, String> {
        if self.generation != generation || !committed.starts_with(&self.committed) {
            return Err("Transcript was reset while dictating into another app".into());
        }
        Ok(&committed[self.committed.len()..])
    }

    pub fn advance(&mut self, committed: &str) {
        self.committed.clear();
        self.committed.push_str(committed);
    }
}

#[cfg(test)]
mod tests {
    use super::TextCursor;

    #[test]
    fn final_text_is_inserted_once_without_replacing_partial_hypotheses() -> Result<(), String> {
        let mut cursor = TextCursor::default();
        cursor.begin("historical", 2);
        assert_eq!(cursor.pending("historical", 2)?, "");
        assert_eq!(cursor.pending("historical Привет", 2)?, " Привет");
        cursor.advance("historical Привет");
        assert_eq!(cursor.pending("historical Привет", 2)?, "");
        assert_eq!(cursor.pending("historical Привет, мир", 2)?, ", мир");
        assert!(cursor.pending("new text", 2).is_err());
        assert!(cursor.pending("historical Привет", 3).is_err());
        Ok(())
    }
}
