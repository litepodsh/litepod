use clap::{Args, CommandFactory, Parser, Subcommand};
use litepod_client::Client;
use litepod_client::auth::{DeviceLogin, origin};
use litepod_client::settings::{self, t};
use serde_json::json;
use std::{
    io::{self, IsTerminal, Write},
    process::ExitCode,
};

#[derive(Parser)]
#[command(
    name = "litepod",
    version,
    about = t("about")
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    #[arg(help=t("json_help"))]
    #[arg(long, global = true)]
    json: bool,
    #[arg(help=t("host_help"))]
    #[arg(long, global = true)]
    hostname: Option<String>,
}

#[derive(Subcommand)]
enum Command {
    #[command(about=t("config_help"))]
    Config {
        #[arg(long,value_parser=["auto","es","en"],help=t("language_help"))]
        language: Option<String>,
        #[arg(long,value_parser=["auto","light","dark"],help=t("theme_help"))]
        theme: Option<String>,
    },
    #[command(about=t("auth_help"))]
    #[command(subcommand)]
    Auth(Auth),
    #[command(about=t("login_help"))]
    Login(Login),
    #[command(about=t("orgs_help"))]
    Orgs,
    #[command(about=t("apps_help"))]
    Apps {
        #[arg(long, value_name = "ID")]
        org: String,
    },
    #[command(about=t("tui_help"))]
    Tui,
}

#[derive(Subcommand)]
enum Auth {
    #[command(about=t("login_help"))]
    Login(Login),
    #[command(about=t("status_help"))]
    Status,
    #[command(about=t("switch_help"))]
    Switch,
    #[command(about=t("logout_help"))]
    Logout,
}

#[derive(Args)]
struct Login {
    #[arg(help=t("web_help"))]
    #[arg(long, conflicts_with = "with_token")]
    web: bool,
    #[arg(help=t("browser_help"))]
    #[arg(long, conflicts_with = "with_token")]
    no_browser: bool,
    #[arg(help=t("token_help"))]
    #[arg(long)]
    with_token: bool,
}

fn prompt(message: &str) -> Result<String, &'static str> {
    let mut line = String::new();
    eprint!("{message} ");
    io::stderr().flush().map_err(|_| t("prompt_error"))?;
    io::stdin()
        .read_line(&mut line)
        .map_err(|_| t("input_error"))?;
    Ok(line.trim().to_owned())
}

async fn login(cli: &Cli, args: &Login) -> Result<Client, &'static str> {
    let interactive = io::stdin().is_terminal() && !cli.json;
    let host = match cli.hostname.as_deref() {
        Some(host) => origin(host)?,
        None if interactive => origin(&prompt(t("host_prompt"))?)?,
        None => return Err(t("host_required")),
    };
    let web = if args.web || args.no_browser {
        true
    } else if args.with_token {
        false
    } else if interactive {
        match prompt(t("method"))?.as_str() {
            "" | "1" => true,
            "2" => false,
            _ => return Err(t("select")),
        }
    } else {
        return Err(t("method_required"));
    };
    if web {
        if cli.json {
            return Err(t("oauth_json"));
        }
        let grant = DeviceLogin::start(&host).await?;
        eprintln!("{}\n{}", grant.instructions(), t("authorize_now"));
        if !args.no_browser {
            grant.open();
        }
        grant.wait().await
    } else {
        let token = if interactive {
            rpassword::prompt_password(format!("{} {host} » ", t("token_for")))
                .map_err(|_| t("token_error"))?
        } else if !io::stdin().is_terminal() {
            prompt("")?
        } else {
            return Err(t("stdin"));
        };
        Client::new(&host, token)
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args_os().len() == 1 {
        return match Cli::command().print_help() {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    let cli = Cli::parse();
    match run(&cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if cli.json {
                println!(
                    "{}",
                    json!({"ok":false,"data":null,"error":{"code":"client_error","message":error}})
                );
            } else {
                eprintln!("{error}");
            }
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: &Cli) -> Result<(), &'static str> {
    let host = cli.hostname.as_deref();
    let data = match &cli.command {
        Command::Config { language, theme } => {
            let lang = language
                .as_deref()
                .or(settings::get("language")?)
                .unwrap_or("auto");
            let style = theme.as_deref().unwrap_or(settings::theme());
            if language.is_some() || theme.is_some() {
                settings::update(&[
                    ("language", language.as_deref()),
                    ("theme", theme.as_deref()),
                ])?;
            }
            if !cli.json {
                println!("language = {lang}\ntheme = {style}");
                return Ok(());
            }
            json!({"language":lang,"theme":style})
        }
        Command::Auth(Auth::Logout) => {
            let url = Client::logout(host)?;
            if !cli.json {
                println!("{} {url}.", t("logout"));
                return Ok(());
            }
            json!({"host":url})
        }
        Command::Auth(_) | Command::Login(_) => {
            let client = match &cli.command {
                Command::Auth(Auth::Login(args)) | Command::Login(args) => login(cli, args).await?,
                Command::Auth(Auth::Switch) => {
                    Client::saved(Some(host.ok_or(t("host_required"))?))?
                }
                _ => Client::load(host)?,
            };
            let account = if matches!(cli.command, Command::Auth(Auth::Status)) {
                client.identity().await?
            } else {
                client.save().await?
            };
            if !cli.json {
                println!("{}  ·  {}", client.host(), account.email.escape_debug());
                return Ok(());
            }
            json!({"host":client.host(),"user":account})
        }
        Command::Tui if cli.json => return Err(t("tui_json")),
        Command::Tui => {
            return litepod_tui::run(host).await.map_err(|_| t("tty"));
        }
        Command::Orgs => {
            let orgs = Client::load(host)?.organizations().await?;
            if !cli.json {
                for org in &orgs {
                    println!("{}  {}", org.id.escape_debug(), org.name.escape_debug());
                }
                return Ok(());
            }
            json!(orgs)
        }
        Command::Apps { org } => {
            let apps = Client::load(host)?.apps(org).await?;
            if !cli.json {
                for app in &apps {
                    println!(
                        "{}  {} / {} / {}  {}",
                        app.application.id.escape_debug(),
                        app.project.name.escape_debug(),
                        app.environment.name.escape_debug(),
                        app.application.name.escape_debug(),
                        app.status.escape_debug()
                    );
                }
                return Ok(());
            }
            json!(apps)
        }
    };
    println!("{}", json!({"ok":true,"data":data,"error":null}));
    Ok(())
}
