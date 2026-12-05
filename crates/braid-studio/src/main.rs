//! Braid launcher.
//!
//! Starts the loopback Studio server, prints its URL and opens the default
//! browser. There is no terminal prompt and no command loop.

use braid_studio::{ServerConfig, StudioServer};
use std::env;
use std::process::Command;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Options {
    port: u16,
    token: Option<String>,
    open: bool,
    check: bool,
    version: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            port: 0,
            token: None,
            open: !env_flag("BRAID_NO_OPEN"),
            check: false,
            version: false,
        }
    }
}

fn env_flag(name: &str) -> bool {
    matches!(
        env::var(name).ok().as_deref(),
        Some("1") | Some("true") | Some("yes")
    )
}

fn usage() -> &'static str {
    "braid — local grammar workbench\n\
     \n\
     Usage: braid [--port N] [--no-open] [--token HEX] [--check] [--version]\n\
     \n\
     The server binds 127.0.0.1 only. A random capability token is generated\n\
     unless --token is supplied. The browser opens automatically unless\n\
     --no-open or BRAID_NO_OPEN is set.\n\
     \n\
     --check starts the server, performs one loopback health request, prints\n\
     the result and exits without opening a browser.\n"
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Option<Options>, String> {
    let mut options = Options::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--port" => {
                let value = iter.next().ok_or("missing value for --port")?;
                let port: u16 = value
                    .parse()
                    .map_err(|_| format!("invalid port `{value}`"))?;
                options.port = port;
            }
            "--token" => {
                let value = iter.next().ok_or("missing value for --token")?;
                if value.len() < 8 || !value.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Err("--token must be at least 8 hex characters".to_string());
                }
                options.token = Some(value);
            }
            "--no-open" => options.open = false,
            "--open" => options.open = true,
            "--check" => {
                options.check = true;
                options.open = false;
            }
            "--version" | "-V" => options.version = true,
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    if let Ok(port) = env::var("BRAID_PORT") {
        if let Ok(parsed) = port.parse::<u16>() {
            options.port = parsed;
        }
    }
    if options.token.is_none() {
        if let Ok(token) = env::var("BRAID_TOKEN") {
            if token.len() >= 8 && token.chars().all(|c| c.is_ascii_hexdigit()) {
                options.token = Some(token);
            }
        }
    }
    Ok(Some(options))
}

fn open_browser(url: &str) -> bool {
    let (program, args): (&str, Vec<&str>) = if cfg!(target_os = "macos") {
        ("open", vec![url])
    } else if cfg!(target_os = "windows") {
        ("cmd", vec!["/C", "start", "", url])
    } else {
        ("xdg-open", vec![url])
    };
    Command::new(program)
        .args(args)
        .spawn()
        .map(|_| true)
        .unwrap_or(false)
}

fn main() {
    let args = env::args().skip(1);
    let options = match parse_args(args) {
        Ok(Some(options)) if options.version => {
            println!("braid {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Ok(Some(options)) => options,
        Ok(None) => {
            print!("{}", usage());
            return;
        }
        Err(message) => {
            eprintln!("braid: {message}");
            eprintln!("{}", usage());
            std::process::exit(2);
        }
    };
    let server = match StudioServer::start(ServerConfig {
        port: options.port,
        token: options.token,
        ..ServerConfig::default()
    }) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("braid: could not bind 127.0.0.1:{}: {error}", options.port);
            std::process::exit(1);
        }
    };
    let url = server.url();
    if options.check {
        match braid_studio::http_get(server.addr(), "/api/health", None) {
            Ok(response) if response.contains("200 OK") => {
                println!("{{\"ok\":true,\"url\":\"{url}\"}}");
                return;
            }
            Ok(response) => {
                eprintln!("braid: health check failed: {response}");
                std::process::exit(1);
            }
            Err(error) => {
                eprintln!("braid: health check failed: {error}");
                std::process::exit(1);
            }
        }
    }
    println!("Braid Studio: {url}");
    println!("Braid binds 127.0.0.1 only. Press Ctrl-C to stop.");
    if options.open && !open_browser(&url) {
        println!("Could not launch a browser automatically; open the URL above.");
    }
    // Give the accept thread a moment to start so an immediately connecting
    // browser never races the listener's first poll.
    thread::sleep(Duration::from_millis(30));
    server.run_forever();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Option<Options>, String> {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn defaults_open_an_ephemeral_port() {
        let options = parse(&[]).unwrap().unwrap();
        assert_eq!(options.port, 0);
        assert!(options.token.is_none());
        assert!(options.open);
        assert!(!options.check);
        assert!(!options.version);
    }

    #[test]
    fn parses_explicit_flags() {
        let token = braid_studio::generate_token();
        let options = parse(&["--port", "4321", "--token", token.as_str(), "--no-open"])
            .unwrap()
            .unwrap();
        assert_eq!(options.port, 4321);
        assert_eq!(options.token.as_deref(), Some(token.as_str()));
        assert!(!options.open);
        assert!(!options.check);
    }

    #[test]
    fn help_is_not_an_error() {
        assert!(parse(&["--help"]).unwrap().is_none());
        assert!(parse(&["-h"]).unwrap().is_none());
    }

    #[test]
    fn malformed_arguments_are_rejected() {
        assert!(parse(&["--port"]).is_err());
        assert!(parse(&["--port", "x"]).is_err());
        assert!(parse(&["--token", "short"]).is_err());
        assert!(parse(&["--token", "zzzzzzzz"]).is_err());
        assert!(parse(&["--unknown"]).is_err());
    }

    #[test]
    fn version_flag_is_recognized() {
        let options = parse(&["--version"]).unwrap().unwrap();
        assert!(options.version);
        let options = parse(&["-V"]).unwrap().unwrap();
        assert!(options.version);
    }

    #[test]
    fn check_mode_is_headless() {
        let options = parse(&["--check"]).unwrap().unwrap();
        assert!(options.check);
        assert!(!options.open);
    }

    #[test]
    fn usage_mentions_loopback_and_token() {
        let text = usage();
        assert!(text.contains("127.0.0.1"));
        assert!(text.contains("token"));
        assert!(text.contains("--no-open"));
        assert!(text.contains("--check"));
        assert!(text.contains("--version"));
    }
}
