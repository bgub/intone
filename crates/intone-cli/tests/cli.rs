use std::io::Write;
use std::process::{Command, Output, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_intone")
}

fn run_cli(args: &[&str], stdin_data: Option<&str>) -> Output {
    let mut cmd = Command::new(bin());
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd.spawn().expect("spawn intone binary");
    if let Some(data) = stdin_data {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(data.as_bytes())
            .expect("write stdin");
    }
    child.wait_with_output().expect("wait for intone")
}

#[test]
fn normalize_positional_and_stdin() {
    let out = run_cli(
        &[
            "-m",
            "-t",
            "bracketed:preserve",
            "-t",
            "parenthesized:strip",
            "-r",
            "kubectl=kube control",
            "--ipa",
            "Pokka=pˈoʊkə",
            "Run **KUBECTL** with Pokka [laughs] for $5 (sighs)!",
        ],
        None,
    );
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        "Run kube control with [Pokka](/pˈoʊkə/) [laughs] for five dollars!"
    );

    let stdin_out = run_cli(
        &["-l", "en-GB", "--json"],
        Some("10⁻¹²\n"),
    );
    assert!(stdin_out.status.success());
    assert_eq!(
        String::from_utf8(stdin_out.stdout).unwrap().trim(),
        "\"ten to the minus twelve\""
    );
}

#[test]
fn chunk_with_custom_abbrev_and_json() {
    let out = run_cli(
        &["--chunk", "--abbrev", "Art.", "--json"],
        Some("See Art. 5. Next sentence.\n"),
    );
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        r#"[{"text":"See Art. five.","break_after":"sentence"},{"text":"Next sentence.","break_after":"none"}]"#
    );
}

#[test]
fn stream_mode_reads_lines_and_flushes_json() {
    let out = run_cli(
        &["-m", "--stream", "--min-chars", "15,60", "--json"],
        Some("Hello **Dr. Chen**, your order is $12.50.\nNext line here!\n"),
    );
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{stdout}");
    assert_eq!(
        lines[0],
        r#"{"text":"Hello Doctor Chen,","break_after":"clause"}"#
    );
    assert!(lines[1].contains("twelve dollars and fifty cents"), "{lines:?}");
}

#[test]
fn detect_pos_version_and_help() {
    let det = run_cli(&["--detect", "Guten Morgen, wie geht es dir?"], None);
    assert!(det.status.success());
    assert_eq!(String::from_utf8(det.stdout).unwrap().trim(), "de");

    let det_json = run_cli(&["--detect", "--json", "12345"], None);
    assert!(det_json.status.success());
    assert_eq!(
        String::from_utf8(det_json.stdout).unwrap().trim(),
        r#"{"lang":null}"#
    );

    let pos = run_cli(&["--pos", "She read the book yesterday."], None);
    assert!(pos.status.success());
    assert_eq!(
        String::from_utf8(pos.stdout).unwrap().trim(),
        "She/PRP read/VBD the/DT book/NN yesterday/NN ./."
    );

    let pos_json = run_cli(&["--pos", "--json", "She read."], None);
    assert!(pos_json.status.success());
    let pj = String::from_utf8(pos_json.stdout).unwrap();
    assert!(pj.contains(r#"{"token":"read","tag":"VBD"}"#), "{pj}");

    let ver = run_cli(&["--version"], None);
    assert!(ver.status.success());
    assert!(String::from_utf8(ver.stdout).unwrap().starts_with("intone "));

    let help = run_cli(&["--help"], None);
    assert!(help.status.success());
    assert!(String::from_utf8(help.stdout).unwrap().contains("Usage:"));
}

#[test]
fn invalid_flags_exit_with_code_2() {
    for bad_args in [
        &["--unknown-flag"][..],
        &["--tags", "missing-colon"][..],
        &["--replace", "missing-equals"][..],
        &["--ipa-format", "bogus"][..],
        &["--max-chars", "not-a-number"][..],
        &["--min-chars", "1,x"][..],
        &["--lang", "english", "hi"][..],
    ] {
        let out = run_cli(bad_args, None);
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit code 2 for {bad_args:?}, got {:?}",
            out.status
        );
        assert!(
            !out.stderr.is_empty(),
            "expected stderr message for {bad_args:?}"
        );
    }
}
