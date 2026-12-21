use crate::Stage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageType {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone)]
pub struct CompilationMessage {
    pub message: String,
    pub kind: MessageType,
    pub stage: Option<Stage>,
    pub line_num: u32,
    pub line_pos: u32,
    pub offset: u32,
    pub length: u32,
}

impl CompilationMessage {
    pub(crate) fn error(stage: Option<Stage>, message: String) -> Self {
        Self {
            message,
            kind: MessageType::Error,
            stage,
            line_num: 0,
            line_pos: 0,
            offset: 0,
            length: 0,
        }
    }

    pub(crate) fn wgsl(error: &naga::front::wgsl::ParseError, source: &str) -> Self {
        let location = error.location(source);
        Self {
            line_num: location.map_or(0, |location| location.line_number),
            line_pos: location.map_or(0, |location| location.line_position),
            offset: location.map_or(0, |location| location.offset),
            length: location.map_or(0, |location| location.length),
            ..Self::error(None, error.message().to_owned())
        }
    }

    pub(crate) fn glslang(stage: Stage, log: &str, source: &str) -> Vec<Self> {
        let messages: Vec<Self> = log
            .lines()
            .filter_map(|line| {
                let (kind, rest) = match line.split_once(": ")? {
                    ("ERROR", rest) => (MessageType::Error, rest),
                    ("WARNING", rest) => (MessageType::Warning, rest),
                    _ => return None,
                };
                let mut parts = rest.splitn(3, ':');
                let (_, line, message) = (parts.next()?, parts.next()?, parts.next()?);
                let line_num = line.trim().parse::<u32>().ok()?;
                let offset = source
                    .lines()
                    .take(line_num.saturating_sub(1) as usize)
                    .map(|line| line.len() + 1)
                    .sum::<usize>();
                Some(Self {
                    kind,
                    line_num,
                    line_pos: 1,
                    offset: offset as u32,
                    ..Self::error(Some(stage), message.trim().to_owned())
                })
            })
            .collect();
        match messages.is_empty() {
            true => vec![Self::error(Some(stage), log.trim().to_owned())],
            false => messages,
        }
    }
}
