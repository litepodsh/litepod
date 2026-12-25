use std::{
    env, fs,
    io::{ErrorKind, Write},
    path::PathBuf,
    sync::{
        LazyLock,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
};
use toml_edit::{DocumentMut, value};

const ES: &str = include_str!("../locales/es.toml");
const EN: &str = include_str!("../locales/en.toml");

fn path() -> Result<PathBuf, &'static str> {
    if let Some(dir) = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
    {
        return Ok(dir.join("litepod/config.toml"));
    }
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .ok_or("HOME")?;
    Ok(PathBuf::from(home).join(".config/litepod/config.toml"))
}

fn read() -> Result<DocumentMut, &'static str> {
    match fs::read_to_string(path()?) {
        Ok(s) => s
            .parse()
            .map_err(|_| "Invalid TOML · ~/.config/litepod/config.toml"),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(DocumentMut::new()),
        Err(_) => Err("Cannot read ~/.config/litepod/config.toml"),
    }
}

static CONFIG: LazyLock<Result<DocumentMut, &str>> = LazyLock::new(read);
pub fn get(key: &str) -> Result<Option<&'static str>, &'static str> {
    Ok(CONFIG
        .as_ref()
        .map_err(|e| *e)?
        .get(key)
        .and_then(|item| item.as_str()))
}

pub fn update(entries: &[(&str, Option<&str>)]) -> Result<(), &'static str> {
    let mut doc = read()?;
    for &(key, entry) in entries {
        if let Some(v) = entry {
            doc[key] = value(v);
        }
    }
    save(doc)
}

pub fn last_org(host: &str) -> Result<Option<String>, &'static str> {
    Ok(read()?
        .get("organizations")
        .and_then(|orgs| orgs.get(host))
        .and_then(|id| id.as_str())
        .map(str::to_owned))
}

pub fn remember_org(host: &str, id: &str) -> Result<(), &'static str> {
    let mut doc = read()?;
    if !doc.contains_key("organizations") {
        doc["organizations"] = toml_edit::Item::Table(toml_edit::Table::new());
    }
    let orgs = doc["organizations"]
        .as_table_like_mut()
        .ok_or(t("write_config"))?;
    if orgs.get(host).and_then(|v| v.as_str()) == Some(id) {
        return Ok(());
    }
    orgs.insert(host, value(id));
    save(doc)
}

fn save(doc: DocumentMut) -> Result<(), &'static str> {
    let file = path()?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let err = t("write_config");
    fs::create_dir_all(file.parent().unwrap()).map_err(|_| err)?;
    let mut out = fs::File::create_new(&tmp).map_err(|_| err)?;
    out.write_all(doc.to_string().as_bytes()).map_err(|_| err)?;
    drop(out);
    fs::rename(tmp, file).map_err(|_| err)
}

fn locale() -> &'static str {
    match get("language").ok().flatten() {
        Some(lang @ ("es" | "en")) => lang,
        _ => {
            let lang = ["LC_ALL", "LC_MESSAGES", "LANG"]
                .into_iter()
                .filter_map(|k| env::var(k).ok())
                .find(|v| !v.is_empty())
                .unwrap_or_default();
            if lang.to_ascii_lowercase().starts_with("es") {
                "es"
            } else {
                "en"
            }
        }
    }
}

const THEMES: [&str; 3] = ["auto", "dark", "light"];
static THEME: LazyLock<AtomicUsize> = LazyLock::new(|| {
    let saved = get("theme").ok().flatten();
    AtomicUsize::new(
        THEMES
            .iter()
            .position(|&v| Some(v) == saved)
            .unwrap_or_default(),
    )
});
pub fn theme() -> &'static str {
    THEMES[THEME.load(Relaxed)]
}

pub fn cycle_theme() -> Result<(), &'static str> {
    let next = (THEME.load(Relaxed) + 1) % THEMES.len();
    update(&[("theme", Some(THEMES[next]))])?;
    THEME.store(next, Relaxed);
    Ok(())
}

static SPANISH: LazyLock<AtomicBool> = LazyLock::new(|| AtomicBool::new(locale() == "es"));
pub fn toggle_language() -> Result<(), &'static str> {
    let next = !SPANISH.load(Relaxed);
    update(&[("language", Some(if next { "es" } else { "en" }))])?;
    SPANISH.store(next, Relaxed);
    Ok(())
}

static ES_STRINGS: LazyLock<DocumentMut> = LazyLock::new(|| ES.parse().expect("es.toml"));
static EN_STRINGS: LazyLock<DocumentMut> = LazyLock::new(|| EN.parse().expect("en.toml"));
pub fn t(key: &'static str) -> &'static str {
    let strings = if SPANISH.load(Relaxed) {
        &ES_STRINGS
    } else {
        &EN_STRINGS
    };
    strings.get(key).and_then(|v| v.as_str()).unwrap_or(key)
}

#[test]
fn languages_match() {
    let es = ES.parse::<DocumentMut>().unwrap();
    let en = EN.parse::<DocumentMut>().unwrap();
    assert_eq!(es.len(), en.len());
    for (k, _) in es.iter() {
        assert!(en.get(k).is_some_and(|v| v.is_str()), "{k}");
    }
}
