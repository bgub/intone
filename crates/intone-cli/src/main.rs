#![forbid(unsafe_code)]

use intone::{
    chunk, detect_language, normalize, pos::pos_tag, Chunk, ChunkConfig, Entry, IpaFormat, Markdown,
    Options, StreamChunker, TagMode, UnsupportedLanguage,
};
use std::env;
use std::error::Error;
use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

const USAGE: &str = "\
intone — Fast multilingual TTS text normalizer, chunker, and English POS tagger.

Usage:
  intone [OPTIONS] [TEXT...]
  echo \"Dr. Chen paid $12.50.\" | intone [OPTIONS]

Options:
  -l, --lang <CODE>        Language code, regional tag (e.g. en-GB), or 'auto' (default: en)
  -m, --markdown           Strip Markdown formatting (preserves inline [word](/ipa/))
  -t, --tags <KIND:MODE>   ssml|bracketed|angle_tags|parenthesized : preserve|strip|text (repeatable)
  -r, --replace <K=V>      Spoken respelling override (repeatable)
      --ipa <K=IPA>        IPA override (repeatable)
      --ipa-format <FMT>   IPA format: markdown|ssml|slashes|raw|template (default: markdown)
  -c, --chunk              Split into TTS chunks
      --max-chars <N>      Maximum length per chunk (default: 280)
      --min-chars <N,...>  Minimum length per chunk, or a ramp (default: 0; 20,60,120 with --stream)
      --abbrev <WORD>      Custom non-splitting abbreviation (repeatable; e.g. Art., q.d.)
      --stream             Stream-chunk line-by-line from stdin (or positional text)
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
    chunking: ChunkConfig,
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
    let mut cli = Cli::default();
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
            "-m" | "--markdown" => cli.opts.markdown = Markdown::Strip,
            "-t" | "--tags" => {
                let spec = next_val(&arg, &mut args)?;
                let (kind, mode) = spec
                    .split_once(':')
                    .ok_or_else(|| format!("Expected KIND:MODE for {arg}, got {spec:?}"))?;
                cli.opts.tags.set(kind, mode.parse::<TagMode>()?)?;
            }
            "-r" | "--replace" => {
                let spec = next_val(&arg, &mut args)?;
                let (term, spoken) = spec
                    .split_once('=')
                    .ok_or_else(|| format!("Expected TERM=SPOKEN for {arg}, got {spec:?}"))?;
                cli.opts.lexicon.insert(term, Entry::respell(spoken));
            }
            "--ipa" => {
                let spec = next_val(&arg, &mut args)?;
                let (term, ipa) = spec
                    .split_once('=')
                    .ok_or_else(|| format!("Expected TERM=IPA for {arg}, got {spec:?}"))?;
                cli.opts.lexicon.insert(term, Entry::ipa(ipa));
            }
            "--ipa-format" => {
                cli.opts.ipa_format = next_val(&arg, &mut args)?.parse::<IpaFormat>()?;
            }
            "-c" | "--chunk" => cli.chunk_mode = true,
            "--max-chars" => {
                let v = next_val(&arg, &mut args)?;
                cli.chunking.max_chars = v
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid integer for {arg}: {v:?}"))?;
            }
            "--min-chars" => {
                let v = next_val(&arg, &mut args)?;
                let ramp = v
                    .split(',')
                    .map(|n| n.trim().parse::<usize>())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| format!("Expected integers for {arg}, got {v:?}"))?;
                cli.chunking.min_chars = Some(ramp);
            }
            "--abbrev" => cli.chunking.abbreviations.push(next_val(&arg, &mut args)?),
            "--stream" => cli.stream_mode = true,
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

fn run(cli: Cli) -> Result<(), Box<dyn Error>> {
    let mut out = io::stdout().lock();

    if cli.stream_mode {
        let mut stream = StreamChunker::new(cli.chunking, &cli.opts)?;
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
        return Ok(emit_stream_chunks(&tail, cli.json, &mut out)?);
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
        let chunks = chunk(&input, cli.chunking, &cli.opts)?;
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

    let normalized = normalize(&input, &cli.opts)?;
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
            Err(e)
                if e.downcast_ref::<io::Error>()
                    .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe) =>
            {
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("intone: {e}");
                if e.is::<UnsupportedLanguage>() {
                    ExitCode::from(2)
                } else {
                    ExitCode::FAILURE
                }
            }
        },
        Ok(None) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("intone: {e}");
            ExitCode::from(2)
        }
    }
}
