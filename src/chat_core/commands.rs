#[derive(Debug, PartialEq, Copy, Clone)]
pub enum Command {
    Help,
    Clear,
    Stats,
    Quit,
    Temp(Option<f32>),
}

pub fn parse_command(input: &str) -> Option<Command> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Only the whole message is a command. Anything else goes to the model, such
    // as "Temperature in Paris?".
    match trimmed.to_lowercase().as_str() {
        "help" => Some(Command::Help),
        "clear" => Some(Command::Clear),
        "stats" => Some(Command::Stats),
        "quit" | "exit" | "bye" => Some(Command::Quit),
        "temp" => Some(Command::Temp(None)),
        other => parse_temp_value(other).map(|value| Command::Temp(Some(value))),
    }
}

/// The number in `temp <number>`.
fn parse_temp_value(input: &str) -> Option<f32> {
    let mut words = input.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("temp"), Some(value), None) => value.parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_commands() {
        assert_eq!(parse_command("help"), Some(Command::Help));
        assert_eq!(parse_command("clear"), Some(Command::Clear));
        assert_eq!(parse_command("stats"), Some(Command::Stats));
        assert_eq!(parse_command("quit"), Some(Command::Quit));
        assert_eq!(parse_command("exit"), Some(Command::Quit));
        assert_eq!(parse_command("bye"), Some(Command::Quit));
    }

    #[test]
    fn parses_temp_without_value() {
        assert_eq!(parse_command("temp"), Some(Command::Temp(None)));
        assert_eq!(parse_command("temp   "), Some(Command::Temp(None)));
    }

    #[test]
    fn parses_temp_with_value() {
        assert_eq!(parse_command("temp 1.2"), Some(Command::Temp(Some(1.2))));
    }

    #[test]
    fn parses_commands_in_any_case() {
        assert_eq!(parse_command(" HELP "), Some(Command::Help));
        assert_eq!(parse_command("Temp"), Some(Command::Temp(None)));
        assert_eq!(parse_command("TEMP 0.5"), Some(Command::Temp(Some(0.5))));
    }

    #[test]
    fn sentences_that_start_with_a_command_are_messages() {
        for message in [
            "Temperature in Paris?",
            "temp in Paris?",
            "Temp 20 or 30 today?",
            "Template literals in JavaScript",
            "temporary files",
            "help me with Rust",
            "clear skies tomorrow?",
            "stats for the Lions",
            "exit codes in bash",
            "quit smoking tips",
            "bye bye in French",
        ] {
            assert_eq!(parse_command(message), None, "{message}");
        }
    }

    #[test]
    fn ignores_unknown() {
        assert_eq!(parse_command("hello"), None);
        assert_eq!(parse_command(""), None);
    }
}
