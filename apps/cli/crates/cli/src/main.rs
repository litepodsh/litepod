use clap::{Args, CommandFactory, Parser, Subcommand};
use litepod_client::Client;
use litepod_client::auth::{DeviceLogin, origin};
use serde_json::json;
use std::{
    io::{self, IsTerminal, Write},
    process::ExitCode,
};

#[derive(Parser)]
#[command(
    name = "litepod",
    version,
    about = "Consulta tu instancia con LITEPOD_URL y LITEPOD_TOKEN"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Emitir JSON para scripts y agentes
    #[arg(long, global = true)]
    json: bool,
    /// Dominio o URL de tu instancia
    #[arg(long, global = true)]
    hostname: Option<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Conectar o cambiar de instancia
    #[command(subcommand)]
    Auth(Auth),
    /// Conectar con OAuth o un token personal
    Login(Login),
    /// Listar las organizaciones disponibles
    Orgs,
    /// Listar aplicaciones de una organización
    Apps {
        #[arg(long, value_name = "ID")]
        org: String,
    },
    /// Abrir la consola interactiva
    Tui,
}

#[derive(Subcommand)]
enum Auth {
    /// Conectar con OAuth o un token personal
    Login(Login),
    /// Verificar la conexión activa
    Status,
    /// Activar una instancia guardada con --hostname
    Switch,
    /// Eliminar la sesión local
    Logout,
}

#[derive(Args)]
struct Login {
    /// Autorizar en el navegador (OAuth, 90 días)
    #[arg(long, conflicts_with = "with_token")]
    web: bool,
    /// Mostrar la URL sin abrirla
    #[arg(long, conflicts_with = "with_token")]
    no_browser: bool,
    /// Leer un token personal desde stdin
    #[arg(long)]
    with_token: bool,
}

fn prompt(message: &str) -> Result<String, &'static str> {
    let mut line = String::new();
    eprint!("{message} ");
    io::stderr()
        .flush()
        .map_err(|_| "No se pudo mostrar la pregunta")?;
    io::stdin()
        .read_line(&mut line)
        .map_err(|_| "No se pudo leer la entrada")?;
    Ok(line.trim().to_owned())
}

async fn login(cli: &Cli, args: &Login) -> Result<Client, &'static str> {
    let interactive = io::stdin().is_terminal() && !cli.json;
    let host = match cli.hostname.as_deref() {
        Some(host) => origin(host)?,
        None if interactive => origin(&prompt("Dominio de tu instancia Litepod")?)?,
        None => return Err("Indica --hostname"),
    };
    let web = if args.web || args.no_browser {
        true
    } else if args.with_token {
        false
    } else if interactive {
        match prompt("1  OAuth en navegador (90 días)\n2  Personal Access Token\nSelecciona [1]")?
            .as_str()
        {
            "" | "1" => true,
            "2" => false,
            _ => return Err("Selecciona 1 o 2"),
        }
    } else {
        return Err("Indica --with-token o --web");
    };
    if web {
        if cli.json {
            return Err("OAuth requiere confirmación en el navegador, usa --with-token con JSON");
        }
        let grant = DeviceLogin::start(&host).await?;
        eprintln!(
            "{}\nAutoriza tu terminal en los próximos 10 minutos.",
            grant.instructions()
        );
        if !args.no_browser {
            grant.open();
        }
        grant.wait().await
    } else {
        let token = if interactive {
            rpassword::prompt_password(format!("Token para {host} » "))
                .map_err(|_| "No se pudo leer el token")?
        } else if !io::stdin().is_terminal() {
            prompt("")?
        } else {
            return Err("Pasa el token por stdin");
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
        Command::Auth(Auth::Logout) => {
            let url = Client::logout(host)?;
            if !cli.json {
                println!(
                    "Sesión local eliminada. Revoca la credencial en los tokens de tu cuenta en {url}."
                );
                return Ok(());
            }
            json!({"host":url})
        }
        Command::Auth(_) | Command::Login(_) => {
            let client = match &cli.command {
                Command::Auth(Auth::Login(args)) | Command::Login(args) => login(cli, args).await?,
                Command::Auth(Auth::Switch) => {
                    Client::saved(Some(host.ok_or("Indica --hostname")?))?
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
        Command::Tui if cli.json => return Err("La TUI no admite --json"),
        Command::Tui => {
            return litepod_tui::run(host)
                .await
                .map_err(|_| "La TUI requiere una terminal interactiva");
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
