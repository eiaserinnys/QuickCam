//! 편집기 키, 그리고 화살표와 Space를 egui의 초점 이동보다 먼저 쓰는 처리.

use egui::{Context, EventFilter, Key, Modifiers};

use super::{Command, EditSession, Focus, Step};

impl EditSession {
    pub(super) fn keys(&mut self, context: &Context) -> Vec<Command> {
        let mut commands = Vec::new();
        context.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::Escape) {
                if self.confirm_discard {
                    commands.push(Command::Keep);
                } else if self.typing {
                    // 첫 Esc는 칸에서 나가기만 한다.
                    self.delay_shown = None;
                    self.focus = Some(Focus::Save);
                } else if self.crop.is_some() {
                    commands.push(Command::CancelCrop);
                } else {
                    commands.push(Command::Close);
                }
            }
            if self.confirm_discard || self.typing {
                return;
            }
            // Space는 초점 받은 단추를 누르지 않고 재생에 쓴다.
            if input.consume_key(Modifiers::NONE, Key::Space) {
                commands.push(Command::TogglePlay);
            }
            let command_shift = Modifiers::COMMAND | Modifiers::SHIFT;
            for (modifiers, key, command) in [
                (command_shift, Key::Z, Command::Redo),
                (Modifiers::COMMAND, Key::Z, Command::Undo),
                (Modifiers::COMMAND, Key::Y, Command::Redo),
                (Modifiers::COMMAND, Key::A, Command::SelectAll),
                (Modifiers::NONE, Key::Delete, Command::Delete),
                (
                    Modifiers::SHIFT,
                    Key::ArrowUp,
                    Command::Extend(Step::Previous),
                ),
                (
                    Modifiers::SHIFT,
                    Key::ArrowDown,
                    Command::Extend(Step::Next),
                ),
                (Modifiers::SHIFT, Key::Home, Command::Extend(Step::First)),
                (Modifiers::SHIFT, Key::End, Command::Extend(Step::Last)),
                (Modifiers::NONE, Key::ArrowUp, Command::Previous),
                (Modifiers::NONE, Key::ArrowDown, Command::Next),
                (Modifiers::NONE, Key::Home, Command::First),
                (Modifiers::NONE, Key::End, Command::Last),
            ] {
                if input.consume_key(modifiers, key) {
                    commands.push(command);
                }
            }
        });
        commands
    }

    pub(super) fn restore_focus(&mut self, context: &Context) {
        if self.restore.is_none() {
            return;
        }
        // 대화상자 층이 남은 그림에서는 아래 단추가 초점을 받지 못한다.
        if context.memory(|memory| memory.top_modal_layer().is_none()) {
            if let Some(id) = self.restore.take() {
                context.memory_mut(|memory| memory.request_focus(id));
            }
        }
        context.request_repaint();
    }

    pub(super) fn after_frame(&mut self, context: &Context) {
        self.typing = context.text_edit_focused();
        if self.confirm_discard || self.restore.is_some() {
            return;
        }
        let Some(focused) = context.memory(|memory| memory.focused()) else {
            return;
        };
        self.last_focus = Some(focused);
        if !self.typing {
            // 위아래 화살표는 초점이 아니라 프레임 선택을 옮긴다.
            let filter = EventFilter {
                vertical_arrows: true,
                ..EventFilter::default()
            };
            context.memory_mut(|memory| memory.set_focus_lock_filter(focused, filter));
        }
    }
}
