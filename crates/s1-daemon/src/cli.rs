pub(crate) mod chat;
pub(crate) mod connect;
mod connect_prompt;
#[cfg(all(debug_assertions, feature = "dev-ws"))]
pub(crate) mod dev_ws;
pub(crate) mod environment;

pub(crate) mod remote;

fn printable(text: &str) -> String {
    text.escape_debug()
        .to_string()
        .replace("\\'", "'")
        .replace("\\\"", "\"")
}

#[cfg(test)]
mod tests {
    use super::printable;

    #[test]
    fn names_print_as_written_and_cannot_control_the_terminal() {
        for name in ["Ming's 工作室", "the \"big\" Mac"] {
            assert_eq!(printable(name), name);
        }
        assert_eq!(
            printable("a\u{1b}[31mb\u{202e}c\n"),
            "a\\u{1b}[31mb\\u{202e}c\\n"
        );
    }
}
