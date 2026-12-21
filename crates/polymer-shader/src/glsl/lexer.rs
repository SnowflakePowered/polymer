#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenKind {
    Ident,
    Number,
    Punct,
    Directive,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Token<'a> {
    pub kind: TokenKind,
    pub text: &'a str,
    pub start: usize,
}

impl<'a> Token<'a> {
    pub fn end(&self) -> usize {
        self.start + self.text.len()
    }

    pub fn lex(source: &'a str) -> Vec<Self> {
        let bytes = source.as_bytes();
        let mut tokens = Vec::new();
        let mut start = 0;
        while start < bytes.len() {
            let first = bytes[start];
            let number = first.is_ascii_digit()
                || (first == b'.' && bytes.get(start + 1).is_some_and(u8::is_ascii_digit));
            let (kind, end) = match first {
                _ if first.is_ascii_whitespace() => {
                    start += 1;
                    continue;
                }
                b'#' => (
                    TokenKind::Directive,
                    Self::scan(bytes, start, |byte, _| byte != b'\n'),
                ),
                _ if first.is_ascii_alphabetic() || first == b'_' => (
                    TokenKind::Ident,
                    Self::scan(bytes, start, |byte, _| {
                        byte.is_ascii_alphanumeric() || byte == b'_'
                    }),
                ),
                _ if number => (
                    TokenKind::Number,
                    Self::scan(bytes, start, |byte, previous| {
                        byte.is_ascii_alphanumeric()
                            || byte == b'.'
                            || (matches!(byte, b'+' | b'-') && matches!(previous, b'e' | b'E'))
                    }),
                ),
                _ => (
                    TokenKind::Punct,
                    start + source[start..].chars().next().map_or(1, char::len_utf8),
                ),
            };
            tokens.push(Self {
                kind,
                text: source[start..end].trim_end(),
                start,
            });
            start = end;
        }
        tokens
    }

    fn scan(bytes: &[u8], start: usize, accept: impl Fn(u8, u8) -> bool) -> usize {
        (start + 1..bytes.len())
            .find(|&index| !accept(bytes[index], bytes[index - 1]))
            .unwrap_or(bytes.len())
    }
}
