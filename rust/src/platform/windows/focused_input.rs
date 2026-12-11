//! Safe UI Automation editor adapter. Never touches the clipboard or
//! injects into a password box; OS COM and keyboard FFI stay inside the crate.
use uiautomation::{
    UIAutomation, UIElement,
    patterns::UITextPattern,
    types::{ControlType, TextPatternRangeEndpoint, TextUnit},
};

#[derive(Clone)]
pub struct EditorTarget {
    automation: UIAutomation,
    element: UIElement,
}

impl EditorTarget {
    pub fn capture() -> Result<Option<Self>, String> {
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
            return Ok(None);
        }
        if element.is_password().map_err(|error| error.to_string())? {
            return Ok(None);
        }
        if element
            .get_process_id()
            .map_err(|error| error.to_string())?
            == std::process::id()
        {
            return Ok(None);
        }
        Ok(Some(Self {
            automation,
            element,
        }))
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

    /// Enables live replacement only when the editor exposes a collapsed
    /// selection through TextPattern. Other editors receive finalized text.
    pub fn supports_live_preview(&self) -> bool {
        self.element
            .get_pattern::<UITextPattern>()
            .and_then(|pattern| pattern.get_selection())
            .is_ok_and(|selection| {
                selection.len() == 1 && selection[0].get_text(1).is_ok_and(|value| value.is_empty())
            })
    }

    /// Replace ONLY the interim text Iris itself inserted immediately before
    /// the editor caret. Never select whole input values or use the clipboard.
    pub fn replace_owned(&self, old: &str, replacement: &str) -> Result<(), String> {
        if old == replacement {
            return Ok(());
        }
        self.can_write()?;
        if !old.is_empty() {
            self.select_owned_suffix(old)?;
        }
        if replacement.is_empty() {
            // A selected range is removed with a single Backspace. Never
            // use this path when no verified owned range is selected.
            self.element
                .send_keys("{BACKSPACE}", 0)
                .map_err(|error| error.to_string())
        } else {
            self.element
                .send_text(replacement, 0)
                .map_err(|error| error.to_string())
        }
    }

    fn select_owned_suffix(&self, old: &str) -> Result<(), String> {
        let count = i32::try_from(old.chars().count()).map_err(|e| e.to_string())?;
        if count == 0 || count > 2048 {
            return Err("Provisional dictation text exceeded the safe selection limit".into());
        }
        let pattern = self
            .element
            .get_pattern::<UITextPattern>()
            .map_err(|error| error.to_string())?;
        let mut selections = pattern.get_selection().map_err(|error| error.to_string())?;
        if selections.len() != 1 {
            return Err("The editor selection changed during dictation".into());
        }
        let range = selections.remove(0);
        if !range
            .get_text(1)
            .map_err(|error| error.to_string())?
            .is_empty()
        {
            return Err("Editor text is selected; provisional replacement was cancelled".into());
        }
        let moved = range
            .move_endpoint_by_unit(TextPatternRangeEndpoint::Start, TextUnit::Character, -count)
            .map_err(|error| error.to_string())?;
        if moved != -count || range.get_text(count).map_err(|error| error.to_string())? != old {
            return Err("Editor caret moved; provisional replacement was cancelled".into());
        }
        range.select().map_err(|error| error.to_string())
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
