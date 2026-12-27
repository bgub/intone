#![forbid(unsafe_code)]

use intone::{
    chunk, detect_language, normalize, pos_tag, Chunk, ChunkConfig, IpaFormat, Markdown, Options,
    StreamChunker, StreamConfig, TagMode, TagPreset,
};
use std::env;
use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

const USAGE: &str = "\
intone — Fast multilingual TTS text normalizer, chunker, and English POS tagger.

Usage:
  intone [OPTIONS] [TEXT...]
  echo \"Dr. Chen paid $12.50.\" | intone [OPTIONS]

Options:
  -l, --lang <CODE>        Target ISO-639 language code or 'auto' (default: en)
      --variety <VAR>      Regional variety (e.g. en-US, en-GB, en-AU)
  -m, --markdown           Strip Markdown formatting (preserves inline [word](/ipa/))
  -t, --tags <P:M>         Tag rule preset:mode (repeatable; e.g. bracketed:preserve, ssml:strip)
  -r, --replace <K=V>      Case-insensitive spoken respelling override (repeatable)
      --ipa <K=IPA>        Case-sensitive IPA override (repeatable)
      --ipa-format <FMT>   IPA format: markdown|ssml|slashes|raw|template (default: markdown)
  -c, --chunk              Split into TTS chunks
      --max-chars <N>      Maximum length per chunk (default: 280)
      --min-chars <N>      Minimum length before flushing a chunk (default: 0)
      --pack               Pack multiple sentences up to --max-chars
      --weighted           Weight CJK/Hangul syllables at 2.5x Latin chars
      --abbrev <WORD>      Custom non-splitting abbreviation (repeatable; e.g. Art., q.d.)
      --stream             Stream-chunk line-by-line from stdin (or positional text)
      --schedule <LIST>    Comma-separated streaming ramp (default: 20,60,120)
      --detect             Detect language of input and print ISO-639 code
      --pos                Run embedded English POS tagger
      --json               Emit JSON output
  -V, --version            Print version
  -h, --help               Print help";

#[derive(Default)]
struct Cli {
    opts: Options,
    chunk_mode: bool,
    stream_mode: bool,
    detect_mode: bool,
    pos_mode: bool,
    json: bool,
    max_chars: usize,
    min_chars: usize,
    by_sentence: bool,
    weighted: bool,
    abbreviations: Vec<String>,
    schedule: Vec<usize>,
    positional: Vec<String>,
}

fn json_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn format_chunk_json(c: &Chunk) -> String {
    format!(
        "{{\"text\":{},\"break_after\":{}}}",
        json_quote(&c.text),
        json_quote(c.break_after.as_str())
    )
}

fn next_val(flag: &str, iter: &mut impl Iterator<Item = String>) -> Result<String, String> {
    iter.next()
        .ok_or_else(|| format!("Missing value for {flag}"))
}

fn parse_args() -> Result<Option<Cli>, String> {
    let mut cli = Cli {
        opts: Options::default(),
        max_chars: 280,
        min_chars: 0,
        by_sentence: true,
        schedule: StreamConfig::default().schedule,
        ..Default::default()
    };

    let mut args = env::args().skip(1);
    let mut raw_positional = false;
    while let Some(arg) = args.next() {
        if raw_positional {
            cli.positional.push(arg);
            continue;
        }
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("intone {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--" => raw_positional = true,
            "-l" | "--lang" => cli.opts.lang = next_val(&arg, &mut args)?,
            "--variety" => cli.opts.variety = Some(next_val(&arg, &mut args)?),
            "-m" | "--markdown" => cli.opts.markdown = Markdown::Strip,
            "-t" | "--tags" => {
                let spec = next_val(&arg, &mut args)?;
                let (preset, mode) = spec
                    .split_once(':')
                    .ok_or_else(|| format!("Expected PRESET:MODE for {arg}, got {spec:?}"))?;
                cli.opts
                    .tags
                    .push((preset.parse::<TagPreset>()?, mode.parse::<TagMode>()?));
            }
            "-r" | "--replace" => {
                let spec = next_val(&arg, &mut args)?;
                let (term, spoken) = spec
                    .split_once('=')
                    .ok_or_else(|| format!("Expected TERM=SPOKEN for {arg}, got {spec:?}"))?;
                cli.opts.lexicon.replace_ci(term, spoken);
            }
            "--ipa" => {
                let spec = next_val(&arg, &mut args)?;
                let (term, ipa) = spec
                    .split_once('=')
                    .ok_or_else(|| format!("Expected TERM=IPA for {arg}, got {spec:?}"))?;
                cli.opts.lexicon.ipa(term, ipa);
            }
            "--ipa-format" => {
                cli.opts.ipa_format = next_val(&arg, &mut args)?.parse::<IpaFormat>()?;
            }
            "-c" | "--chunk" => cli.chunk_mode = true,
            "--max-chars" => {
                let v = next_val(&arg, &mut args)?;
                cli.max_chars = v
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid integer for {arg}: {v:?}"))?;
            }
            "--min-chars" => {
                let v = next_val(&arg, &mut args)?;
                cli.min_chars = v
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid integer for {arg}: {v:?}"))?;
            }
            "--pack" => cli.by_sentence = false,
            "--weighted" => cli.weighted = true,
            "--abbrev" => cli.abbreviations.push(next_val(&arg, &mut args)?),
            "--stream" => cli.stream_mode = true,
            "--schedule" => {
                let v = next_val(&arg, &mut args)?;
                cli.schedule = v
                    .split(',')
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| {
                        s.trim()
                            .parse::<usize>()
                            .map_err(|_| format!("Invalid schedule number: {s:?}"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
            }
            "--detect" => cli.detect_mode = true,
            "--pos" => cli.pos_mode = true,
            "--json" => cli.json = true,
            other if other.starts_with('-') => {
                return Err(format!("Unknown option {other:?} (try --help)"));
            }
            _ => cli.positional.push(arg),
        }
    }
    Ok(Some(cli))
}

fn read_input(positional: &[String]) -> io::Result<String> {
    if !positional.is_empty() {
        return Ok(positional.join(" "));
    }
    let mut buf = String::new();
    io::stdin().read_to_string(&mut buf)?;
    Ok(buf)
}

fn emit_stream_chunks(chunks: &[Chunk], json: bool, out: &mut impl Write) -> io::Result<()> {
    for c in chunks {
        if json {
            writeln!(out, "{}", format_chunk_json(c))?;
        } else {
            writeln!(out, "{}", c.text)?;
        }
    }
    out.flush()
}

fn run(cli: Cli) -> io::Result<()> {
    let mut out = io::stdout().lock();

    if cli.stream_mode {
        let cfg = StreamConfig {
            max_chars: cli.max_chars,
            schedule: cli.schedule,
            weighted: cli.weighted,
            abbreviations: cli.abbreviations,
        };
        let mut stream = StreamChunker::with_config(cfg, &cli.opts);
        if !cli.positional.is_empty() {
            let input = cli.positional.join(" ");
            let emitted = stream.push(&input);
            emit_stream_chunks(&emitted, cli.json, &mut out)?;
        } else {
            let stdin = io::stdin();
            let mut reader = stdin.lock();
            let mut line = String::new();
            while reader.read_line(&mut line)? > 0 {
                let emitted = stream.push(&line);
                emit_stream_chunks(&emitted, cli.json, &mut out)?;
                line.clear();
            }
        }
        let tail = stream.flush();
        return emit_stream_chunks(&tail, cli.json, &mut out);
    }

    let input = read_input(&cli.positional)?;

    if cli.detect_mode {
        let lang = detect_language(&input);
        if cli.json {
            match lang {
                Some(code) => writeln!(out, "{{\"lang\":{}}}", json_quote(code))?,
                None => writeln!(out, "{{\"lang\":null}}")?,
            }
        } else if let Some(code) = lang {
            writeln!(out, "{code}")?;
        }
        return Ok(());
    }

    if cli.pos_mode {
        let tagged = pos_tag(&input);
        if cli.json {
            let items: Vec<String> = tagged
                .iter()
                .map(|(w, t)| format!("{{\"token\":{},\"tag\":{}}}", json_quote(w), json_quote(t)))
                .collect();
            writeln!(out, "[{}]", items.join(","))?;
        } else {
            let line: Vec<String> = tagged.iter().map(|(w, t)| format!("{w}/{t}")).collect();
            writeln!(out, "{}", line.join(" "))?;
        }
        return Ok(());
    }

    if cli.chunk_mode {
        let cfg = ChunkConfig {
            max_chars: cli.max_chars,
            min_chars: cli.min_chars,
            by_sentence: cli.by_sentence,
            weighted: cli.weighted,
            abbreviations: cli.abbreviations,
        };
        let chunks = chunk(&input, cfg, &cli.opts);
        if cli.json {
            let items: Vec<String> = chunks.iter().map(format_chunk_json).collect();
            writeln!(out, "[{}]", items.join(","))?;
        } else {
            for c in chunks {
                writeln!(out, "{}", c.text)?;
            }
        }
        return Ok(());
    }

    let normalized = normalize(&input, &cli.opts);
    if cli.json {
        writeln!(out, "{}", json_quote(&normalized))?;
    } else {
        writeln!(out, "{normalized}")?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match parse_args() {
        Ok(Some(cli)) => match run(cli) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("intone: {e}");
                ExitCode::FAILURE
            }
        },
        Ok(None) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("intone: {e}");
            ExitCode::from(2)
        }
    }
}
