//! 녹화를 마친 뒤: 편집기와 저장 창을 오가고, 저장하고, 닫는다.

use quickcam_win::screen;

use super::{Mode, QuickCam};
use crate::bar::BarFocus;
use crate::editor::EditRequest;
use crate::save_session::SaveSession;
use crate::save_view::{SaveAction, SaveFocus, Stage};

impl QuickCam {
    /// 편집기의 「저장」: 편집한 프로젝트로 저장 창을 연다.
    fn open_save(&mut self) {
        let Mode::Edit(editor) = std::mem::replace(&mut self.mode, Mode::Ready) else {
            return;
        };
        let session = SaveSession::new(
            self.context.clone(),
            editor.dir().to_owned(),
            editor.project().clone(),
            editor.audio_missing,
        );
        self.mode = Mode::Save(Box::new(session), editor);
        self.show_save_window();
    }

    /// 저장 창의 「편집」.
    pub fn edit_again(&mut self) {
        if self.session().is_none_or(|session| session.is_saving()) {
            return;
        }
        let Mode::Save(session, mut editor) = std::mem::replace(&mut self.mode, Mode::Ready) else {
            return;
        };
        if session.saved.is_some() {
            editor.mark_saved();
        }
        editor.resume();
        self.mode = Mode::Edit(editor);
        self.show_editor_window();
    }

    /// 편집기와 저장 창을 닫고 임시 녹화를 지운 뒤 막대로 돌아간다.
    fn close_recording(&mut self) {
        match std::mem::replace(&mut self.mode, Mode::Ready) {
            Mode::Edit(editor) | Mode::Save(_, editor) => editor.discard(),
            mode => self.mode = mode,
        }
        self.show_bar_window();
        self.exclude_window(true);
        self.frame.set_visible(true);
        self.bar.focus = Some(BarFocus::Record);
    }

    pub(super) fn edit_request(&mut self, request: EditRequest) {
        match request {
            EditRequest::Save => self.open_save(),
            EditRequest::Discard => self.close_recording(),
        }
    }

    pub(super) fn save_action(&mut self, action: SaveAction, window: &eframe::Frame) {
        let Mode::Save(session, _) = &mut self.mode else {
            return;
        };
        match action {
            SaveAction::Format(_) | SaveAction::Quality(_) => session.choices_changed(),
            SaveAction::Save => {
                let extension = session.model.format.extension();
                let chosen = rfd::FileDialog::new()
                    .set_parent(window)
                    .set_file_name(format!("퀵캠-{}.{extension}", screen::timestamp_name()))
                    .add_filter(extension.to_uppercase(), &[extension])
                    .save_file();
                match chosen {
                    Some(path) => session.save(path),
                    None => session.model.focus = Some(SaveFocus::Save),
                }
            }
            SaveAction::OpenFolder => {
                if let Some(path) = &session.saved
                    && let Err(error) = screen::reveal_in_explorer(path)
                {
                    session.model.stage = Stage::Failed(format!("{error:#}"));
                }
            }
            SaveAction::Edit => self.edit_again(),
            SaveAction::Close => self.request_close_save(),
            SaveAction::Discard => self.close_recording(),
            SaveAction::Keep => {
                session.model.confirm_discard = false;
                session.model.focus = Some(SaveFocus::Save);
            }
        }
    }

    /// 저장 창을 닫는다. 아직 저장하지 않았으면 버릴지 먼저 묻는다.
    pub(super) fn request_close_save(&mut self) {
        let Mode::Save(session, _) = &mut self.mode else {
            return;
        };
        if session.is_saving() {
            return;
        }
        if session.saved.is_some() {
            self.close_recording();
        } else {
            session.model.confirm_discard = true;
            session.model.focus = Some(SaveFocus::Keep);
        }
    }
}
