//! `ShellBuilder` wraps a task command so its stdin reads from the null device,
//! with one wrapper per shell family, in both `build` and `build_no_quote`.

use moon_util::shell::Shell;
use moon_util::shell_builder::ShellBuilder;

/// Runs `build_no_quote` for `program` with stdin redirected.
fn no_quote_redirected(program: &str, command: &str, args: &[&str]) -> (String, Vec<String>) {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    ShellBuilder::new(&Shell::Program(program.to_owned()), false)
        .redirect_stdin_to_dev_null()
        .build_no_quote(Some(command.to_owned()), &args)
}

/// Runs `build` for `program` with stdin redirected.
fn quoted_redirected(program: &str, command: &str, args: &[&str]) -> (String, Vec<String>) {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    ShellBuilder::new(&Shell::Program(program.to_owned()), false)
        .redirect_stdin_to_dev_null()
        .build(Some(command.to_owned()), &args)
}

/// Catches `build_no_quote` losing or changing a shell family's stdin
/// wrapper (or the `-i -c` / `-C` / `/S /C` launch arguments): a task started
/// through it would then wait on the terminal's stdin instead of reading EOF.
/// Arguments stay unquoted here, so `a b` reaches the shell as two words.
#[test]
fn build_no_quote_wraps_each_shell_family_for_a_null_stdin() {
    assert_eq!(
        no_quote_redirected("sh", "echo", &["a b"]),
        (
            "sh".to_owned(),
            vec![
                "-i".to_owned(),
                "-c".to_owned(),
                "exec </dev/null; echo a b".to_owned()
            ]
        )
    );
    assert_eq!(
        no_quote_redirected("nu", "echo", &["a b"]),
        (
            "nu".to_owned(),
            vec![
                "-i".to_owned(),
                "-c".to_owned(),
                "(echo a b\n) </dev/null".to_owned()
            ]
        )
    );
    assert_eq!(
        no_quote_redirected("powershell", "echo", &["a b"]),
        (
            "powershell".to_owned(),
            vec!["-C".to_owned(), "$null | & {echo a b\n}".to_owned()]
        )
    );
    assert_eq!(
        no_quote_redirected("cmd", "echo", &["a b"]),
        (
            "cmd".to_owned(),
            vec![
                "/S".to_owned(),
                "/C".to_owned(),
                "\"echo a b< NUL\"".to_owned()
            ]
        )
    );
}

/// Catches `build` losing or changing the PowerShell or cmd stdin wrapper,
/// the two families its existing unit tests never redirect: a task launched
/// in those shells would then block on the terminal's stdin.
#[test]
fn build_wraps_powershell_and_cmd_for_a_null_stdin() {
    assert_eq!(
        quoted_redirected("powershell", "echo", &["hi"]),
        (
            "powershell".to_owned(),
            vec!["-C".to_owned(), "$null | & {echo hi\n}".to_owned()]
        )
    );
    assert_eq!(
        quoted_redirected("cmd", "echo", &["hi"]),
        (
            "cmd".to_owned(),
            vec![
                "/S".to_owned(),
                "/C".to_owned(),
                "\"echo hi< NUL\"".to_owned()
            ]
        )
    );
}

/// Catches either builder applying the stdin wrapper (or appending launch
/// arguments) when there is no task command: the shell must then start with
/// only the arguments it was configured with.
#[test]
fn no_task_command_keeps_the_configured_arguments_only() {
    let shell = Shell::WithArguments {
        program: "sh".to_owned(),
        args: vec!["-l".to_owned()],
        title_override: None,
    };
    let expected = ("sh".to_owned(), vec!["-l".to_owned()]);
    assert_eq!(
        ShellBuilder::new(&shell, false)
            .redirect_stdin_to_dev_null()
            .build(None, &[]),
        expected
    );
    assert_eq!(
        ShellBuilder::new(&shell, false)
            .redirect_stdin_to_dev_null()
            .build_no_quote(None, &[]),
        expected
    );
}

/// Catches the cmd stdin redirect being glued onto a trailing lone-digit
/// argument: cmd reads a single digit right before `<` as the handle to
/// redirect (Microsoft's "Using command redirection operators": `2<` is
/// handle 2), so `echo a 2< NUL` drops the `2` and prints `a`. The expected
/// output is what cmd prints for `echo a 2`, hand-checked in a console.
#[cfg(windows)]
#[test]
fn cmd_redirect_keeps_a_trailing_single_digit_argument() {
    let output = ShellBuilder::new(&Shell::Program("cmd".to_owned()), true)
        .non_interactive()
        .redirect_stdin_to_dev_null()
        .build_std_command(Some("echo".to_owned()), &["a".to_owned(), "2".to_owned()])
        .output()
        .expect("cmd runs");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim_end(), "a 2");
}

/// Catches the PowerShell stdin wrapper closing its script block on the
/// task command's own line: a trailing `# comment` then swallows the `}` and
/// the task fails to parse. Expected stdout is what
/// `powershell -C "echo hi # note"` prints (`about_Comments`: a `#` comment
/// runs to the end of the line).
#[cfg(windows)]
#[test]
fn powershell_redirect_keeps_a_trailing_comment_closed() {
    let (program, args) = ShellBuilder::new(&Shell::Program("powershell".to_owned()), true)
        .non_interactive()
        .redirect_stdin_to_dev_null()
        .build(Some("echo hi # note".to_owned()), &[]);
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .expect("powershell runs");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim_end(), "hi");
}
